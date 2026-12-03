//! # Domain 1: Discovery, Registry & Health Check
//!
//! **Role**: Plugin Lifecycle & Package Manager (Pure Core + Imperative Shell & Facade)
//!
//! Responsible for:
//! - M2.2: Plugin Registration & indexing
//! - M2.3: Plugin Discovery (scan directory, validate manifest & sub-contracts)
//! - Querying compatible plugins based on image/AOI target
//! - Running fast environment/dependency healthcheck
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/01_DOMAIN_1_DISCOVERY_REGISTRY.md`

mod discovery_core;
mod discovery_io;
mod healthcheck_io;
mod index;
mod manifest_validator;
mod section_validators;
#[cfg(test)]
mod tests;

pub(crate) use discovery_io::{
    discover_plugins, get_installed_plugins_internal, get_plugin_details_internal,
    query_compatible_plugins_internal, reload_plugins_internal,
};
pub(crate) use healthcheck_io::check_plugin_health_internal;
#[allow(unused_imports)]
pub(crate) use healthcheck_io::execute_healthcheck;
#[allow(unused_imports)]
pub(crate) use index::is_safe_relative_path;
pub use index::{is_compatible, PluginRegistry};
pub(crate) use manifest_validator::{parse_and_validate_plugin_yaml, ValidatedPluginContract};

use super::error::CommandError;
use super::models::{HealthStatusDto, PluginDetailsDto, PluginSummaryDto, TargetDescriptorDto};

/// Returns a lightweight summary list of all installed plugins for UI cards and menus.
#[tauri::command]
pub async fn get_installed_plugins(
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    get_installed_plugins_internal(&state)
        .await
        .map_err(Into::into)
}

/// Rescans the plugins directory from disk and updates the in-memory registry.
#[tauri::command]
pub async fn reload_plugins(
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    reload_plugins_internal(&state).await.map_err(Into::into)
}

/// Returns the fully resolved bundle including manifest and sub-contracts for a specific plugin.
#[tauri::command]
pub async fn get_plugin_details(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<PluginDetailsDto, CommandError> {
    get_plugin_details_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}

/// Filters and returns only installed plugins capable of processing the given image or AOI target.
#[tauri::command]
pub async fn query_compatible_plugins(
    target: TargetDescriptorDto,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    query_compatible_plugins_internal(target, &state)
        .await
        .map_err(Into::into)
}

/// Runs a fast pre-flight liveness and dependency health check on a plugin entrypoint.
#[tauri::command]
pub async fn check_plugin_health(
    plugin_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<HealthStatusDto, CommandError> {
    check_plugin_health_internal(&plugin_id, &state)
        .await
        .map_err(Into::into)
}
