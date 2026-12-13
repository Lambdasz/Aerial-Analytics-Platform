//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk foto drone Modul 03.
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `get_project_photo_sessions`: Mengambil daftar sesi aktif beserta jumlah foto geotagged & jumlah sesi archived.
//! - `get_photos`: Mengambil daftar metadata foto drone geotagged dari sesi aktif Modul 1.

use super::drone_photo_storage_io as photo_store;
use super::drone_photo_struct::PhotoMetadata;
use super::photo_session_struct::ProjectPhotoSessionsSummary;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;

/// Mengambil ringkasan sesi penerbangan aktif dan jumlah foto geotagged untuk Session Selector Modul 03.
#[tauri::command]
pub fn get_project_photo_sessions(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
) -> Result<ProjectPhotoSessionsSummary, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        photo_store::get_project_photo_sessions(conn, project_id.as_deref())
    })
}

/// Mengambil daftar foto drone geotagged dari tabel `image` Modul 1.
///
/// Secara default sesi berstatus `archived` disembunyikan (`include_archived = false`).
#[tauri::command]
pub fn get_photos(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
    session_id: Option<String>,
    session_ids: Option<Vec<String>>,
    latest_populated_session_only: Option<bool>,
    include_archived: Option<bool>,
) -> Result<Vec<PhotoMetadata>, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        photo_store::get_photos_filtered(
            conn,
            project_id.as_deref(),
            session_id.as_deref(),
            session_ids.as_deref(),
            latest_populated_session_only.unwrap_or(false),
            include_archived.unwrap_or(false),
        )
    })
}
