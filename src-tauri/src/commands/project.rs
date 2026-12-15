use uuid::Uuid;

use crate::models::duplicate_match::DuplicateMatch;
use crate::models::session::ProjectImageStats;
use crate::models::Project;
use crate::modules::module_01 as flight_session;
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "DB_LOCK_POISONED".to_string(),
        message: e.to_string(),
    }
}

/// Creates a new mapping project.
#[tauri::command]
pub fn create_project(
    store: tauri::State<SessionStore>,
    name: String,
    description: Option<String>,
) -> Result<Project, CommandError> {
    Ok(store.create_project(name, description)?)
}

/// Fetches a single project by id.
#[tauri::command]
pub fn get_project(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
) -> Result<Project, CommandError> {
    Ok(store.get_project(project_id)?)
}

/// Lists every project.
#[tauri::command]
pub fn list_projects(store: tauri::State<SessionStore>) -> Result<Vec<Project>, CommandError> {
    Ok(store.list_projects()?)
}

/// Updates a project's name and description.
#[tauri::command]
pub fn update_project(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
    name: String,
    description: Option<String>,
) -> Result<Project, CommandError> {
    Ok(store.update_project(project_id, name, description)?)
}

/// Deletes a project and all its sessions.
#[tauri::command]
pub fn delete_project(
    state: tauri::State<AppState>,
    store: tauri::State<SessionStore>,
    project_id: Uuid,
) -> Result<(), CommandError> {
    // Imports and moves change files and rows under this lock.
    let _guard = state.db.lock().map_err(lock_err)?;
    Ok(store.delete_project(project_id)?)
}

/// Counts images across all sessions in a project.
#[tauri::command]
pub fn count_images_by_project(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
) -> Result<u32, CommandError> {
    Ok(store.count_images_by_project(project_id)?)
}

/// Resolves retained images by ID within the originating project.
#[tauri::command]
pub async fn get_duplicate_matches(
    store: tauri::State<'_, SessionStore>,
    project_id: Uuid,
    image_ids: Vec<Uuid>,
) -> Result<Vec<DuplicateMatch>, CommandError> {
    Ok(store.get_duplicate_matches(project_id, image_ids)?)
}

/// Reads the persisted image count and mean sharpness across all sessions in a project.
#[tauri::command]
pub fn get_project_image_stats(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
) -> Result<ProjectImageStats, CommandError> {
    Ok(store.get_project_image_stats(project_id)?)
}
