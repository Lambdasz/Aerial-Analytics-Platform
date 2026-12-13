//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk foto drone.
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `get_photos`: Command untuk mengambil daftar metadata seluruh foto drone yang tersimpan.

use super::drone_photo_storage_io as store;
use super::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;

/// Mengambil daftar foto drone yang tersimpan di SQLite (sumber `image` Modul 1 + tabel `photo`).
///
/// Seluruh parameter filter bersifat opsional sehingga pemanggilan tanpa argumen tetap
/// mengembalikan seluruh foto geotagged yang tersedia.
#[tauri::command]
pub fn get_photos(
    state: tauri::State<'_, crate::AppState>,
    project_id: Option<String>,
    session_id: Option<String>,
    latest_populated_session_only: Option<bool>,
) -> Result<Vec<PhotoMetadata>, CommandError> {
    ipc_handler::handle_db_command(&state, |conn| {
        store::get_photos_filtered(
            conn,
            project_id.as_deref(),
            session_id.as_deref(),
            latest_populated_session_only.unwrap_or(false),
        )
    })
}
