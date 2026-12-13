//! Berkas ini berisi handler perintah IPC (Tauri Command) untuk Spatial Result (Modul 3).
//!
//! Daftar Fungsi Handler IPC:
//! - `get_saved_spatial_results`: Mengambil seluruh data Spatial Result yang tersimpan di SQLite.
//! - `get_saved_spatial_results_summary`: Mengambil ringkasan ringan Spatial Result untuk daftar/kartu UI.
//! - `get_saved_spatial_result`: Mengambil satu data Spatial Result lengkap berdasarkan layer ID.
//! - `update_saved_spatial_result`: Memperbarui atribut aman Spatial Result (nama layer, warna, icon, foto, field, edit fitur).
//! - `count_spatial_result_dependents`: Menghitung dependensi terkait sebelum konfirmasi hapus.
//! - `delete_saved_spatial_result`: Menghapus Spatial Result beserta fitur & layer terkait dari SQLite.

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::sp_result::sqlite_store;
use crate::modules::module_03::sp_result::types::{
    DeleteSpatialResultSummary, LayerPayload, SpatialResultSummary, UpdateSpatialResultPayload,
};
use crate::plugin_manager::error::CommandError;

/// Mengambil data Spatial Result yang tersimpan di SQLite (berbasis proyek, menyembunyikan sesi arsip).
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

/// Mengambil daftar ringkasan Spatial Result (ringan) berbasis proyek untuk daftar/kartu UI.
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

/// Mengambil satu data Spatial Result lengkap berdasarkan layer ID dari database SQLite.
#[tauri::command]
pub fn get_saved_spatial_result(
    store: tauri::State<'_, MapStore>,
    layer_id: String,
) -> Result<LayerPayload, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::get_saved_spatial_result(conn, &layer_id)
    })
}

/// Memperbarui field aman Spatial Result (layer_name, display_color, icon, feature_edits) di SQLite.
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

/// Menghitung dependensi sebelum dialog konfirmasi hapus di SQLite.
#[tauri::command]
pub fn count_spatial_result_dependents(
    store: tauri::State<'_, MapStore>,
    id: String,
) -> Result<DeleteSpatialResultSummary, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        sqlite_store::count_spatial_result_dependents(conn, &id)
    })
}

/// Menghapus Spatial Result yang tersimpan berdasarkan layer ID dari SQLite.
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
