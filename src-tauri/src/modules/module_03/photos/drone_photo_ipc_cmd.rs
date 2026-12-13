//! Tauri IPC command endpoint implementations for Module 03 drone photos.
//!
//! Command functions defined in this file:
//! - `get_project_photo_sessions`: Retrieves active sessions with geotagged photo counts and archived session count.
//! - `get_photos`: Retrieves geotagged drone photo metadata from Module 1 active sessions.

use super::drone_photo_storage_io as photo_store;
use super::drone_photo_struct::PhotoMetadata;
use super::photo_session_struct::ProjectPhotoSessionsSummary;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;

/// Retrieves the active flight sessions summary and geotagged photo counts for the Module 03 Session Selector.
#[tauri::command]
pub fn get_project_photo_sessions(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
) -> Result<ProjectPhotoSessionsSummary, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        photo_store::get_project_photo_sessions(conn, project_id.as_deref())
    })
}

/// Retrieves geotagged drone photos from Module 1's `image` table.
///
/// By default, `archived` sessions are hidden (`include_archived = false`).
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
