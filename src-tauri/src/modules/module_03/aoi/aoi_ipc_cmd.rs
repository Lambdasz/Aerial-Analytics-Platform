//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk Area of Interest (AOI).
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `create_aoi_cmd`: Command untuk memvalidasi dan membuat objek AOI Feature di memori.
//! - `save_new_aoi_cmd`: Command untuk memvalidasi, membuat, dan menyimpan AOI baru ke disk secara atomik.
//! - `save_aoi`: Command untuk menyimpan pembaruan objek AOI yang ada ke disk.
//! - `get_saved_aois`: Command untuk mengambil daftar seluruh AOI yang tersimpan di disk.
//! - `delete_saved_aoi`: Command untuk menghapus AOI tertentu dari disk berdasarkan ID.

use super::aoi_builder_logic;
use super::aoi_entity_struct::CreateAoiInput;
use super::aoi_ipc_struct::{
    AoiFeatureResponse, CreateAoiRequest, DeleteAoiRequest, DeleteAoiResponse,
    GetSavedAoisResponse, SaveAoiRequest, SaveNewAoiRequest,
};
use super::aoi_storage_io;
use crate::modules::module_03::{error::MapControllerError, geometry, ipc_handler};
use crate::plugin_manager::error::CommandError;

/// Membuat validated AOI (Area of Interest) GeoJSON Feature secara fungsional.
#[tauri::command]
pub fn create_aoi_cmd(request: CreateAoiRequest) -> Result<AoiFeatureResponse, CommandError> {
    ipc_handler::handle_command(|| -> Result<AoiFeatureResponse, MapControllerError> {
        geometry::validate_polygon(&request.polygon)?;

        let area_sq_m = geometry::calculate_area(&request.polygon);
        let perimeter_m = geometry::calculate_perimeter(&request.polygon);

        let aoi = aoi_builder_logic::create_aoi(CreateAoiInput {
            aoi_id: request.aoi_id,
            project_id: request.project_id,
            session_id: request.session_id,
            name: request.name,
            aoi_type: request.aoi_type,
            polygon: request.polygon,
            created_at: request.created_at,
            area_sq_m,
            perimeter_m,
        });

        Ok(AoiFeatureResponse { aoi })
    })
}

/// Membuat validated AOI GeoJSON Feature dan langsung menyimpannya ke database SQLite secara atomik.
#[tauri::command]
pub fn save_new_aoi_cmd(
    state: tauri::State<'_, crate::AppState>,
    request: SaveNewAoiRequest,
) -> Result<AoiFeatureResponse, CommandError> {
    ipc_handler::handle_db_write_command(
        &state,
        |conn| -> Result<AoiFeatureResponse, MapControllerError> {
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

            let saved = aoi_storage_io::save_aoi(conn, aoi_feature)?;
            Ok(AoiFeatureResponse { aoi: saved })
        },
    )
}

/// Menyimpan atau memperbarui data AOI ke database SQLite dari flat DTO `SaveAoiRequest`.
#[tauri::command]
pub fn save_aoi(
    state: tauri::State<'_, crate::AppState>,
    request: SaveAoiRequest,
) -> Result<AoiFeatureResponse, CommandError> {
    ipc_handler::handle_db_write_command(
        &state,
        |conn| -> Result<AoiFeatureResponse, MapControllerError> {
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

            let saved = aoi_storage_io::save_aoi(conn, aoi_feature)?;
            Ok(AoiFeatureResponse { aoi: saved })
        },
    )
}

/// Mengambil seluruh data AOI yang tersimpan pada SQLite.
#[tauri::command]
pub fn get_saved_aois(
    state: tauri::State<'_, crate::AppState>,
) -> Result<GetSavedAoisResponse, CommandError> {
    ipc_handler::handle_db_command(
        &state,
        |conn| -> Result<GetSavedAoisResponse, MapControllerError> {
            let aois = aoi_storage_io::get_saved_aois(conn)?;
            let total = aois.len();
            Ok(GetSavedAoisResponse { aois, total })
        },
    )
}

/// Menghapus AOI yang tersimpan berdasarkan ID dari SQLite.
#[tauri::command]
pub fn delete_saved_aoi(
    state: tauri::State<'_, crate::AppState>,
    request: DeleteAoiRequest,
) -> Result<DeleteAoiResponse, CommandError> {
    ipc_handler::handle_db_write_command(
        &state,
        |conn| -> Result<DeleteAoiResponse, MapControllerError> {
            let success = aoi_storage_io::delete_saved_aoi(conn, &request.aoi_id)?;
            Ok(DeleteAoiResponse {
                success,
                aoi_id: request.aoi_id,
            })
        },
    )
}
