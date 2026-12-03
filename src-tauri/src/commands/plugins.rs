//! Thin Tauri IPC command wrappers for Module 2 (Plugin System & Extension Manager).
//!
//! Each `#[tauri::command]` wrapper parses/forwards IPC parameters and delegates
//! immediately to the corresponding domain imperative shell in
//! `crate::plugin_manager::{registry, lifecycle, executor}`.

use std::path::Path;

use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::executor::{self, JobHandleDto, JobStatusDto, StartJobRequestDto};
use crate::plugin_manager::lifecycle;
use crate::plugin_manager::models::{
    HealthStatusDto, PluginDetailsDto, PluginSummaryDto, StandardJobResultDto, TargetDescriptorDto,
};
use crate::plugin_manager::registry;

/// Returns a lightweight summary list of all installed plugins for UI cards and menus.
#[tauri::command]
pub async fn get_installed_plugins(
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    registry::get_installed_plugins_internal(&state)
        .await
        .map_err(Into::into)
}

/// Rescans the plugins directory from disk and updates the in-memory registry.
#[tauri::command]
pub async fn reload_plugins(
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    registry::reload_plugins_internal(&state)
        .await
        .map_err(Into::into)
}

/// Returns the fully resolved bundle including manifest and sub-contracts for a specific plugin.
#[tauri::command]
pub async fn get_plugin_details(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<PluginDetailsDto, CommandError> {
    registry::get_plugin_details_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}

/// Filters and returns only installed plugins capable of processing the given image or AOI target.
#[tauri::command]
pub async fn query_compatible_plugins(
    target: TargetDescriptorDto,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    registry::query_compatible_plugins_internal(target, &state)
        .await
        .map_err(Into::into)
}

/// Runs a fast pre-flight liveness and dependency health check on a plugin entrypoint.
#[tauri::command]
pub async fn check_plugin_health(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<HealthStatusDto, CommandError> {
    registry::check_plugin_health_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}

/// Installs a new plugin from a user-provided `.zip` archive file.
#[tauri::command]
pub async fn install_plugin(
    archive_path: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<PluginSummaryDto, CommandError> {
    lifecycle::install_plugin_internal(Path::new(&archive_path), &state)
        .await
        .map_err(Into::into)
}

/// Permanently uninstalls an existing user-installed plugin.
#[tauri::command]
pub async fn remove_plugin(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    lifecycle::remove_plugin_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}

/// Toggles active/inactive status of a plugin and flushes changes to `plugin_state.yaml`.
#[tauri::command]
pub async fn set_plugin_status(
    plugin_id: String,
    enabled: bool,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    lifecycle::set_plugin_status_internal(&plugin_id, enabled, &state)
        .await
        .map_err(Into::into)
}

/// Updates and persists custom parameter overrides configured by the user.
#[tauri::command]
pub async fn update_plugin_config(
    plugin_id: String,
    custom_params: serde_json::Value,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    lifecycle::update_plugin_config_internal(&plugin_id, custom_params, &state)
        .await
        .map_err(Into::into)
}

/// Initiates an asynchronous plugin analysis job.
#[tauri::command]
pub async fn start_plugin_job(
    request: StartJobRequestDto,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<JobHandleDto, CommandError> {
    executor::start_plugin_job_internal(request, Some(app), &state).await
}

/// Forcibly terminates an in-flight plugin job.
#[tauri::command]
pub async fn abort_plugin_job(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    executor::abort_plugin_job_internal(&job_id, &state).await
}

/// Polls the current lifecycle state of a job.
#[tauri::command]
pub async fn get_job_status(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<JobStatusDto, CommandError> {
    executor::get_job_status_internal(&job_id, &state)
        .await
        .map_err(Into::into)
}

/// Delivers the full analytical result to downstream modules.
#[tauri::command]
pub async fn get_job_result(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<StandardJobResultDto, CommandError> {
    executor::get_job_result_internal(&job_id, &state).await
}
