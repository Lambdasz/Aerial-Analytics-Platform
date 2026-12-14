//! Thin Tauri IPC command wrappers for Module 2 (Plugin System & Extension Manager).
//!
//! Each `#[tauri::command]` wrapper parses/forwards IPC parameters and delegates
//! immediately to the corresponding domain imperative shell in
//! `crate::plugin_manager::{registry, lifecycle, executor}`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::models::background_task::{TaskSnapshot, BACKGROUND_TASK_EVENT};
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::assets::{self, AssetStatusDto};
use crate::plugin_manager::error::{CommandError, PluginError};
use crate::plugin_manager::executor::{
    self, JobHandleDto, JobStatusDto, RetentionPolicy, RetentionSettingsDto, RunCleanupPreviewDto,
    RunCleanupReportDto, StartJobRequestDto,
};
use crate::plugin_manager::lifecycle;
use crate::plugin_manager::models::{
    HealthStatusDto, PluginDetailsDto, PluginSummaryDto, StandardJobResultDto, TargetDescriptorDto,
};
use crate::plugin_manager::registry;
use crate::plugin_manager::result_store::ResultStore;
use crate::services::background_tasks::BackgroundTasks;
use tauri::{Emitter, Manager};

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

/// Permanently uninstalls an installed plugin.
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
    let session_store = app
        .try_state::<SessionStore>()
        .ok_or_else(|| CommandError {
            code: "STATE_ERROR".to_string(),
            message: "SessionStore state is unavailable".to_string(),
        })?
        .inner()
        .clone();
    executor::start_plugin_job_internal(request, Some(app), &state, &session_store).await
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

/// Lists a plugin's downloadable assets (model weights) and whether each is
/// already on disk. Empty for a plugin that declares none.
#[tauri::command]
pub async fn get_plugin_assets(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<AssetStatusDto>, CommandError> {
    let declared = {
        let registry = state.plugins.read().await;
        registry
            .plugins
            .get(&plugin_id)
            .map(|bundle| bundle.manifest.assets.clone())
            .ok_or_else(|| PluginError::NotFound(plugin_id.clone()))?
    };
    tauri::async_runtime::spawn_blocking(move || assets::asset_statuses(&plugin_id, &declared))
        .await
        .map_err(|err| CommandError {
            code: "ASSET_STATUS_FAILED".to_string(),
            message: err.to_string(),
        })
}

/// Starts downloading a plugin's missing assets as a background task and
/// returns it. The UI asks the user first, showing each file's host and size.
///
/// # Errors
/// `NOTHING_TO_DOWNLOAD` when every asset is already present, and
/// `DOWNLOAD_RUNNING` when this plugin is already downloading.
#[tauri::command]
pub async fn download_plugin_assets(
    app: tauri::AppHandle,
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<TaskSnapshot, CommandError> {
    let (name, declared) = {
        let registry = state.plugins.read().await;
        let bundle = registry
            .plugins
            .get(&plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.clone()))?;
        (
            bundle.manifest.metadata.name.clone(),
            bundle.manifest.assets.clone(),
        )
    };
    let statuses = assets::asset_statuses(&plugin_id, &declared);
    let missing: Vec<_> = declared
        .into_iter()
        .zip(statuses)
        .filter(|(_, status)| !status.present)
        .map(|(asset, _)| asset)
        .collect();
    if missing.is_empty() {
        return Err(CommandError {
            code: "NOTHING_TO_DOWNLOAD".to_string(),
            message: format!("every asset of '{plugin_id}' is already downloaded"),
        });
    }
    let tasks = app.state::<BackgroundTasks>().inner().clone();
    let emitter = app.clone();
    assets::start_download_task(tasks, plugin_id.clone(), name, missing, move |snapshot| {
        let _ = emitter.emit(BACKGROUND_TASK_EVENT, snapshot);
    })
    .ok_or_else(|| CommandError {
        code: "DOWNLOAD_RUNNING".to_string(),
        message: format!("the assets of '{plugin_id}' are already downloading"),
    })
}

/// Reads the persisted `run_retention.yaml` settings and any `AAP_JOB_RETENTION_DAYS` override.
pub(crate) fn get_job_retention_policy_impl(
    config_path: Option<&Path>,
    env_raw: Option<&str>,
) -> RetentionSettingsDto {
    let loaded = executor::read_retention_config(config_path);
    executor::resolve_retention_settings(&loaded, env_raw)
}

/// Persists `policy` to `run_retention.yaml` (always allowed even when an env override is active)
/// and returns the resulting settings DTO.
pub(crate) fn set_job_retention_policy_impl(
    config_path: Option<&Path>,
    env_raw: Option<&str>,
    policy: RetentionPolicy,
) -> Result<RetentionSettingsDto, CommandError> {
    executor::write_retention_config(config_path, policy)?;
    let loaded = executor::read_retention_config(config_path);
    Ok(executor::resolve_retention_settings(&loaded, env_raw))
}

/// Computes a dry-run preview of unreferenced run folders eligible for manual cleanup.
pub(crate) async fn preview_unreferenced_plugin_runs_impl(
    state: &crate::AppState,
    result_store: &ResultStore,
    roots: &[PathBuf],
    min_age: Duration,
) -> Result<RunCleanupPreviewDto, CommandError> {
    let tracker_dirs = executor::collect_tracker_output_dirs(state).await;
    let store = result_store.clone();
    let roots = roots.to_vec();
    tokio::task::spawn_blocking(move || {
        executor::preview_unreferenced_cleanup(&store, &roots, &tracker_dirs, min_age)
    })
    .await
    .map_err(|err| CommandError {
        code: "CLEANUP_PREVIEW_FAILED".to_string(),
        message: format!("Run cleanup preview task failed: {err}"),
    })?
}

/// Deletes unreferenced run folders older than `min_age` across `roots`.
pub(crate) async fn cleanup_unreferenced_plugin_runs_impl(
    state: &crate::AppState,
    result_store: &ResultStore,
    roots: &[PathBuf],
    min_age: Duration,
) -> Result<RunCleanupReportDto, CommandError> {
    let tracker_dirs = executor::collect_tracker_output_dirs(state).await;
    let store = result_store.clone();
    let roots = roots.to_vec();
    tokio::task::spawn_blocking(move || {
        executor::execute_unreferenced_cleanup(&store, &roots, &tracker_dirs, min_age)
    })
    .await
    .map_err(|err| CommandError {
        code: "CLEANUP_FAILED".to_string(),
        message: format!("Run cleanup task failed: {err}"),
    })?
}

/// Returns the current plugin run-folder retention settings and `run_retention.yaml` status.
#[tauri::command]
pub async fn get_job_retention_policy() -> Result<RetentionSettingsDto, CommandError> {
    let config_path = executor::retention_config_path();
    let env_raw = std::env::var(executor::JOB_RETENTION_ENV).ok();
    tokio::task::spawn_blocking(move || {
        get_job_retention_policy_impl(config_path.as_deref(), env_raw.as_deref())
    })
    .await
    .map_err(|err| CommandError {
        code: "STATE_ERROR".to_string(),
        message: format!("Failed to read retention settings: {err}"),
    })
}

/// Persists the automatic plugin run-folder retention policy (`7_days`, `30_days`, `never`).
#[tauri::command]
pub async fn set_job_retention_policy(
    policy: RetentionPolicy,
) -> Result<RetentionSettingsDto, CommandError> {
    let config_path = executor::retention_config_path();
    let env_raw = std::env::var(executor::JOB_RETENTION_ENV).ok();
    tokio::task::spawn_blocking(move || {
        set_job_retention_policy_impl(config_path.as_deref(), env_raw.as_deref(), policy)
    })
    .await
    .map_err(|err| CommandError {
        code: "STATE_ERROR".to_string(),
        message: format!("Failed to save retention settings: {err}"),
    })?
}

/// Previews how many unreferenced run folders and bytes manual cleanup would delete.
#[tauri::command]
pub async fn preview_unreferenced_plugin_runs(
    state: tauri::State<'_, crate::AppState>,
    result_store: tauri::State<'_, ResultStore>,
) -> Result<RunCleanupPreviewDto, CommandError> {
    let roots = executor::default_cleanup_roots();
    preview_unreferenced_plugin_runs_impl(
        &state,
        &result_store,
        &roots,
        executor::MANUAL_CLEANUP_MIN_AGE,
    )
    .await
}

/// Deletes unreferenced run folders (protecting DB references, in-session jobs, and recent folders).
#[tauri::command]
pub async fn cleanup_unreferenced_plugin_runs(
    state: tauri::State<'_, crate::AppState>,
    result_store: tauri::State<'_, ResultStore>,
) -> Result<RunCleanupReportDto, CommandError> {
    let roots = executor::default_cleanup_roots();
    cleanup_unreferenced_plugin_runs_impl(
        &state,
        &result_store,
        &roots,
        executor::MANUAL_CLEANUP_MIN_AGE,
    )
    .await
}
