//! Tauri IPC command handlers for Spatial Results (Module 3).
//!
//! IPC handler functions:
//! - `get_saved_spatial_results`: Retrieves all Spatial Result records saved in SQLite.
//! - `get_saved_spatial_results_summary`: Retrieves lightweight Spatial Result summaries for UI lists/cards.
//! - `get_saved_spatial_result`: Retrieves a single full Spatial Result record by layer ID.
//! - `update_saved_spatial_result`: Updates safe Spatial Result attributes (layer name, color, icon, photo, fields, feature edits).
//! - `count_spatial_result_dependents`: Counts related dependents before deletion confirmation.
//! - `delete_saved_spatial_result`: Deletes a Spatial Result along with its associated features and layer from SQLite.

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::sp_result::sqlite_store;
use crate::modules::module_03::sp_result::types::{
    DeleteSpatialResultSummary, LayerPayload, SpatialResultSummary, UpdateSpatialResultPayload,
};
use crate::plugin_manager::error::CommandError;

/// Retrieves Spatial Result data saved in SQLite (project-scoped, hiding archived sessions by default).
#[tauri::command]
pub fn get_saved_spatial_results(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
    include_archived: Option<bool>,
) -> Result<Vec<LayerPayload>, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::get_saved_spatial_results_scoped(
            conn,
            project_id.as_deref(),
            include_archived.unwrap_or(false),
        )
    })
}

/// Retrieves project-scoped lightweight Spatial Result summaries for UI lists/cards.
#[tauri::command]
pub fn get_saved_spatial_results_summary(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
    include_archived: Option<bool>,
) -> Result<Vec<SpatialResultSummary>, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::get_saved_spatial_results_summary_scoped(
            conn,
            project_id.as_deref(),
            include_archived.unwrap_or(false),
        )
    })
}

/// Retrieves a single full Spatial Result record by layer ID from SQLite.
#[tauri::command]
pub fn get_saved_spatial_result(
    store: tauri::State<'_, MapStore>,
    layer_id: String,
) -> Result<LayerPayload, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::get_saved_spatial_result(conn, &layer_id)
    })
}

/// Updates safe Spatial Result fields (`layer_name`, `display_color`, `icon`, `feature_edits`) in SQLite.
#[tauri::command]
pub fn update_saved_spatial_result(
    app: tauri::AppHandle,
    store: tauri::State<'_, MapStore>,
    payload: UpdateSpatialResultPayload,
) -> Result<LayerPayload, CommandError> {
    ipc_handler::handle_db_write_and_emit(
        &app,
        &store,
        "spatial_result:saved",
        |conn| sqlite_store::update_saved_spatial_result(conn, payload),
        Clone::clone,
    )
}

/// Counts dependents in SQLite before showing a delete confirmation dialog.
#[tauri::command]
pub fn count_spatial_result_dependents(
    store: tauri::State<'_, MapStore>,
    id: String,
) -> Result<DeleteSpatialResultSummary, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::count_spatial_result_dependents(conn, &id)
    })
}

/// Deletes a saved Spatial Result by layer ID from SQLite.
#[tauri::command]
pub fn delete_saved_spatial_result(
    app: tauri::AppHandle,
    store: tauri::State<'_, MapStore>,
    layer_id: String,
) -> Result<bool, CommandError> {
    ipc_handler::handle_db_write_and_emit(
        &app,
        &store,
        "spatial_result:deleted",
        |conn| sqlite_store::delete_saved_spatial_result(conn, &layer_id),
        |_| serde_json::json!({ "id": &layer_id }),
    )
}
