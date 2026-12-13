//! Imperative shell for plugin directory discovery, registry reloading, and queries.

use std::path::Path;

use super::super::error::PluginError;
use super::super::models::{PluginBundle, PluginDetailsDto, PluginSummaryDto, TargetDescriptorDto};
use super::discovery_core::{
    build_discovery_output, legacy_manifest_skip_warning, DiscoveredPluginCandidate,
};
use super::index::PluginRegistry;

/// Internal helper that reads registered plugin summaries under a short read lock.
///
/// # Purity
/// Imperative shell: acquires async read lock on `app_state.plugins` and delegates
/// pure [`PluginRegistry::get_summaries`] projection without blocking I/O.
pub(crate) async fn get_installed_plugins_internal(
    app_state: &crate::AppState,
) -> Result<Vec<PluginSummaryDto>, PluginError> {
    let registry = app_state.plugins.read().await;
    Ok(registry.get_summaries())
}

/// Internal helper that rescans plugins and computes summaries in `spawn_blocking`
/// before acquiring the registry write lock to swap the new registry in.
///
/// # Purity
/// Imperative shell: performs blocking filesystem discovery via `tokio::task::spawn_blocking`
/// and mutates `app_state.plugins` under a write lock.
pub(crate) async fn reload_plugins_internal(
    app_state: &crate::AppState,
) -> Result<Vec<PluginSummaryDto>, PluginError> {
    let state_path = app_state.state_path.clone();
    let (new_registry, summaries) = tokio::task::spawn_blocking(move || {
        let new_registry = rescan_plugins_from_state_path(state_path.as_deref());
        let summaries = new_registry.get_summaries();
        (new_registry, summaries)
    })
    .await
    .map_err(|e| PluginError::StateError(format!("Failed to reload plugins: {}", e)))?;

    {
        let mut registry = app_state.plugins.write().await;
        *registry = new_registry;
    }

    Ok(summaries)
}

/// Rebuilds the registry from the built-in folder recorded at startup and the
/// user folder holding `state_path`.
///
/// # Purity
/// Impure filesystem I/O: inspects parent directory and scans plugin bundles on disk.
fn rescan_plugins_from_state_path(state_path: Option<&Path>) -> PluginRegistry {
    if let Some(state_path) = state_path {
        if let Some(parent) = state_path.parent() {
            if parent.is_dir() {
                return crate::init_plugin_registry_from_roots(
                    super::roots::builtin_plugins_dir(),
                    parent,
                );
            }
        }
    }
    crate::init_plugin_registry()
}

/// Internal helper to rescan the plugins directory, honoring custom `state_path` if configured.
///
/// # Purity
/// Impure test facade wrapping [`rescan_plugins_from_state_path`].
#[cfg(test)]
pub(super) fn rescan_plugins_internal(app_state: &crate::AppState) -> PluginRegistry {
    rescan_plugins_from_state_path(app_state.state_path.as_deref())
}

/// Internal helper that reads full contract details for a specific plugin under a read lock.
///
/// # Purity
/// Imperative shell: acquires async read lock on `app_state.plugins` and delegates
/// DTO projection to pure [`PluginRegistry::get_details`].
pub(crate) async fn get_plugin_details_internal(
    plugin_id: &str,
    app_state: &crate::AppState,
) -> Result<PluginDetailsDto, PluginError> {
    let registry = app_state.plugins.read().await;
    registry
        .get_details(plugin_id)
        .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))
}

/// Internal helper that filters registered plugins compatible with `target` under a read lock.
///
/// # Purity
/// Imperative shell: acquires async read lock on `app_state.plugins` and delegates
/// pure [`PluginRegistry::query_compatible`] projection without blocking I/O.
pub(crate) async fn query_compatible_plugins_internal(
    target: TargetDescriptorDto,
    app_state: &crate::AppState,
) -> Result<Vec<PluginSummaryDto>, PluginError> {
    let registry = app_state.plugins.read().await;
    Ok(registry.query_compatible(&target))
}

/// Scans the `plugins/` directory and builds a vector of valid `PluginBundle`s.
///
/// Strictly discovers unified `plugin.yaml` contracts; directories lacking `plugin.yaml`
/// are skipped. Fault-tolerant: corrupt or unreadable plugin folders are logged and skipped.
///
/// # Purity
/// Imperative shell: scans `plugins_dir`, reads `plugin.yaml` files into
/// [`DiscoveredPluginCandidate`] values, delegates parallel validation and deterministic
/// sorting to pure [`build_discovery_output`], and logs warnings via `eprintln!`.
pub(crate) fn discover_plugins(plugins_dir: &Path) -> Result<Vec<PluginBundle>, PluginError> {
    if !plugins_dir.exists() {
        return Ok(Vec::new());
    }

    let entries = std::fs::read_dir(plugins_dir).map_err(|e| PluginError::Io(e.to_string()))?;
    let mut candidates = Vec::new();

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Warning: skipping unreadable directory entry: {}", e);
                continue;
            }
        };

        // Absolute paths only: spawning a relative program together with a
        // relative `current_dir` makes glibc resolve the program against the
        // *new* working directory, so `../plugins/x/../plugins/x/...` fails.
        let path = entry.path().canonicalize().unwrap_or_else(|_| entry.path());
        if !path.is_dir() {
            continue;
        }

        let contract_path = path.join("plugin.yaml");
        if !contract_path.is_file() {
            if path.join("manifest.json").is_file() {
                eprintln!("{}", legacy_manifest_skip_warning(&path));
            }
            continue;
        }

        let plugin_yaml_raw = match std::fs::read_to_string(&contract_path) {
            Ok(content) => content,
            Err(e) => {
                eprintln!(
                    "Warning: failed to read plugin contract at {:?}: {}",
                    contract_path, e
                );
                continue;
            }
        };

        candidates.push(DiscoveredPluginCandidate {
            plugin_dir: path,
            plugin_yaml_raw,
        });
    }

    let output = build_discovery_output(candidates);
    for warning in output.warnings {
        eprintln!("{}", warning);
    }

    Ok(output.bundles)
}
