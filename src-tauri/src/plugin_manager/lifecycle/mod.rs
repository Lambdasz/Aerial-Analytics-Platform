//! # Domain 2: Lifecycle & State Persistence
//!
//! **Role**: Plugin Lifecycle & Package Manager (Pure Core + Imperative Shell & Facade)
//!
//! Responsible for:
//! - M2.4: Safe ZIP archive installation with Zip-Slip path traversal defense
//! - M2.5: Enable/disable plugin status toggling
//! - Uninstallation and removal of user-installed plugins
//! - Atomic persistence of mutable state (`plugin_state.yaml`)
//!
//! ## Purity Boundary
//!
//! Pure domain logic (plugin ID validation, staged root resolution, precondition
//! checks, parameter validation, immutable state transitions, and removal
//! planning) lives in [`install_validator`] and [`state_planner`]. All
//! filesystem I/O, ZIP archive extraction, Tauri IPC command handling,
//! `tokio::sync::RwLock` state synchronization, clock reads, UUID temporary
//! naming, and blocking validation dispatch live in [`state_io`],
//! [`archive_io`], and [`operations_io`].
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/02_DOMAIN_2_LIFECYCLE_STATE.md`

mod archive_io;
mod install_validator;
mod operations_io;
mod state_io;
mod state_planner;
#[cfg(test)]
mod tests;

pub(crate) use operations_io::{
    install_plugin_internal, remove_plugin_internal, set_plugin_status_internal,
    update_plugin_config_internal,
};
pub(crate) use state_io::{
    apply_state_to_registry, default_state_path, load_plugin_state, save_plugin_state,
};

use std::path::Path;

use super::error::CommandError;
use super::models::PluginSummaryDto;

/// Installs a new plugin from a user-provided `.zip` archive file.
///
/// **Pre-condition**: `archive_path` points to a valid `.zip` file on disk.  
/// **Post-condition**: Safely extracted into `plugins/<id>/`, validated, and registered in state.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates archive extraction, validation,
/// persistence, and registry registration to `install_plugin_internal`.
#[tauri::command]
pub async fn install_plugin(
    archive_path: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<PluginSummaryDto, CommandError> {
    install_plugin_internal(Path::new(&archive_path), &state)
        .await
        .map_err(Into::into)
}

/// Permanently uninstalls an existing user-installed plugin.
///
/// **Pre-condition**: `plugin_id` exists; source is `user` (not `builtin`); plugin is not running.  
/// **Post-condition**: Plugin folder deleted; entry purged from `plugin_state.yaml`.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates removal planning, disk cleanup,
/// persistence, and registry mutation to `remove_plugin_internal`.
#[tauri::command]
pub async fn remove_plugin(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    remove_plugin_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}

/// Toggles active/inactive status of a plugin and flushes changes to `plugin_state.yaml`.
///
/// Provides the administrative enable/disable lifecycle control exposed to the frontend via Tauri IPC (`invoke("set_plugin_status", { pluginId, enabled })`).
/// Invoked from Module 11 (Extension Manager) when a user activates or deactivates a plugin card or table row,
/// preventing disabled plugins from being selected in analysis workflows or executed by the job supervisor.
///
/// # Arguments
/// * `plugin_id` - Unique identifier string of the target plugin to toggle.
/// * `enabled` - Target status boolean (`true` to enable, `false` to disable).
/// * `state` - Injected Tauri application state containing plugin registry and state stores.
///
/// # Pre-condition
/// - `plugin_id` is registered in memory, and the OS AppData state directory is accessible for atomic file persistence.
///
/// # Post-condition
/// - Updates the in-memory `enabled` flag of the specified plugin and atomically flushes the updated `PluginStateStore` to `plugin_state.yaml` via a temporary file write and atomic rename.
///
/// # Errors
/// - Returns `CommandError` with error code `PLUGIN_NOT_FOUND` if `plugin_id` is not found in the registry or state, or `STATE_ERROR` if serializing and atomically persisting to `plugin_state.yaml` fails.
///
/// # Panics
/// - This function does not panic.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates state persistence and registry
/// status synchronization to `set_plugin_status_internal`.
#[tauri::command]
pub async fn set_plugin_status(
    plugin_id: String,
    enabled: bool,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    set_plugin_status_internal(&plugin_id, enabled, &state)
        .await
        .map_err(Into::into)
}

/// Updates and persists custom parameter overrides configured by the user.
///
/// **Pre-condition**: `plugin_id` exists; parameters conform to plugin's `plugin.yaml`.  
/// **Post-condition**: Overrides saved in state and persisted to disk.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates off-thread parameter validation,
/// persistence, and registry mutation to `update_plugin_config_internal`.
#[tauri::command]
pub async fn update_plugin_config(
    plugin_id: String,
    custom_params: serde_json::Value,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    update_plugin_config_internal(&plugin_id, custom_params, &state)
        .await
        .map_err(Into::into)
}
