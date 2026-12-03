//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk foto drone.
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `get_photos`: Command untuk mengambil daftar metadata seluruh foto drone yang tersimpan.
//! - `import_photo`: Command untuk mengimpor foto drone, membaca EXIF GPS, dan menyimpannya ke disk.

use super::drone_exif_logic as pure;
use super::drone_photo_storage_io as store;
use super::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;
use std::fs;
use std::path::Path;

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

/// Mengimpor foto drone dari path lokal, mengekstrak EXIF, dan menyimpannya ke SQLite.
#[tauri::command]
pub fn import_photo(
    state: tauri::State<'_, crate::AppState>,
    source_path: String,
) -> Result<PhotoMetadata, CommandError> {
    ipc_handler::handle_db_write_command(&state, |conn| -> Result<PhotoMetadata, CommandError> {
        let path = Path::new(&source_path);
        if !path.exists() {
            return Err(CommandError {
                code: "FILE_NOT_FOUND".to_string(),
                message: format!("File tidak ditemukan: {}", source_path),
            });
        }

        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("photo.jpg");

        let bytes = fs::read(path).map_err(MapControllerError::from)?;
        let id = format!(
            "photo_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let created_at = chrono::Utc::now().to_rfc3339();
        let photo = pure::parse_exif(&bytes, file_name, id, created_at)?;

        store::save_photo(conn, &photo)?;
        Ok(photo)
    })
}
