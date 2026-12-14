//! Tauri IPC command endpoints for Area of Interest (AOI).
//!
//! Components and command functions defined in this file:
//! - `save_aoi`: Unified command (upsert) to atomically create or update an AOI in SQLite.
//! - `get_saved_aois`: Command to fetch all saved AOIs from SQLite.
//! - `delete_saved_aoi`: Command to delete a specific AOI from SQLite by ID.

use diesel::sqlite::SqliteConnection;

use super::aoi_builder_logic;
use super::aoi_entity_struct::{AoiFeature, CreateAoiInput};
use super::aoi_ipc_struct::{
    AoiFeatureResponse, DeleteAoiRequest, DeleteAoiResponse, GetSavedAoisResponse, SaveAoiRequest,
};
use super::aoi_storage_io;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::session_scope_logic::normalize_scope_query;
use crate::modules::module_03::{error::MapControllerError, geometry, ipc_handler};
use crate::plugin_manager::error::CommandError;

/// Validates the polygon, computes geodesic area & perimeter, and upserts the AOI into SQLite.
pub(super) fn save_aoi_from_request(
    conn: &mut SqliteConnection,
    request: SaveAoiRequest,
) -> Result<AoiFeature, MapControllerError> {
    geometry::validate_polygon(&request.polygon)?;

    let area_sq_m = geometry::calculate_area(&request.polygon);
    let perimeter_m = geometry::calculate_perimeter(&request.polygon);
    let final_created_at = request
        .created_at
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());

    let aoi_feature = aoi_builder_logic::create_aoi(CreateAoiInput {
        aoi_id: request.aoi_id,
        project_id: request.project_id,
        session_id: request.session_id,
        name: request.name,
        aoi_type: request.aoi_type,
        polygon: request.polygon,
        created_at: final_created_at,
        area_sq_m,
        perimeter_m,
    });

    aoi_storage_io::save_aoi(conn, &aoi_feature)?;
    Ok(aoi_feature)
}

/// Creates or updates an AOI in the SQLite database from a flat `SaveAoiRequest` DTO.
#[tauri::command]
pub fn save_aoi(
    store: tauri::State<'_, MapStore>,
    request: SaveAoiRequest,
) -> Result<AoiFeatureResponse, CommandError> {
    ipc_handler::handle_db_write_command(
        &store,
        |conn| -> Result<AoiFeatureResponse, MapControllerError> {
            let aoi = save_aoi_from_request(conn, request)?;
            Ok(AoiFeatureResponse { aoi })
        },
    )
}

/// Fetches saved AOIs from SQLite filtered by project, session, and archive status.
#[tauri::command]
pub fn get_saved_aois(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
    session_id: Option<String>,
    project_level_only: Option<bool>,
    include_archived: Option<bool>,
) -> Result<GetSavedAoisResponse, CommandError> {
    let query = normalize_scope_query(
        project_id.as_deref(),
        session_id.as_deref(),
        project_level_only.unwrap_or(false),
        include_archived.unwrap_or(false),
    );
    ipc_handler::handle_db_command(
        &store,
        |conn| -> Result<GetSavedAoisResponse, MapControllerError> {
            let aois = aoi_storage_io::get_saved_aois_scoped(conn, &query)?;
            let total = aois.len();
            Ok(GetSavedAoisResponse { aois, total })
        },
    )
}

/// Deletes a saved AOI by ID from SQLite.
#[tauri::command]
pub fn delete_saved_aoi(
    store: tauri::State<'_, MapStore>,
    request: DeleteAoiRequest,
) -> Result<DeleteAoiResponse, CommandError> {
    ipc_handler::handle_db_write_command(
        &store,
        |conn| -> Result<DeleteAoiResponse, MapControllerError> {
            let success = aoi_storage_io::delete_saved_aoi(conn, &request.aoi_id)?;
            Ok(DeleteAoiResponse {
                success,
                aoi_id: request.aoi_id,
            })
        },
    )
}
