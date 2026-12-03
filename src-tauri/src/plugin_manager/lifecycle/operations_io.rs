//! # Domain 2 (Imperative Shell): Lifecycle Workflows
//!
//! Async workflows coordinating blocking-pool archive/state I/O, short
//! `RwLock` snapshots/commits, and pure validation/planning helpers.

use std::path::Path;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::PluginSummaryDto;

use super::archive_io::{commit_staged_plugin, stage_plugin_archive};
use super::install_validator::validate_custom_parameters;
use super::state_io::{
    is_plugin_job_active, load_plugin_state, persist_state_update_blocking,
    plugin_source_from_label, plugins_dir_from_state_path, resolve_state_path, run_blocking_io,
    save_plugin_state,
};
use super::state_planner::{
    plan_plugin_removal, with_config_update, with_status_update, ConfigUpdateInput,
    RemovalPlanInput,
};

/// Internal helper for toggling plugin status and flushing changes to `plugin_state.yaml`.
///
/// Reads a short `(version, source)` snapshot under `plugins.read().await`, computes
/// the next state via [`with_status_update`] and persists inside `tokio::task::spawn_blocking`,
/// and only then mutates the in-memory registry under `plugins.write().await` so persistence
/// failures require no in-memory rollback.
///
/// # Purity
/// Imperative shell: performs async `RwLock` synchronization, clock reads, and
/// blocking-pool atomic disk persistence around pure [`with_status_update`].
pub(crate) async fn set_plugin_status_internal(
    plugin_id: &str,
    enabled: bool,
    app_state: &crate::AppState,
) -> Result<(), PluginError> {
    let (version, source) = {
        let registry = app_state.plugins.read().await;
        let bundle = registry
            .plugins
            .get(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        (
            bundle.manifest.metadata.version.clone(),
            plugin_source_from_label(&bundle.source),
        )
    };

    let plugin_id_owned = plugin_id.to_string();
    persist_state_update_blocking("Status update", app_state, move |store, now_iso| {
        with_status_update(store, &plugin_id_owned, enabled, &version, source, now_iso)
    })
    .await?;

    let mut registry = app_state.plugins.write().await;
    registry.set_status(plugin_id, enabled)?;

    Ok(())
}

/// Internal helper for installing a plugin from a `.zip` archive.
///
/// Offloads archive extraction, staging scan, `plugin.yaml` validation,
/// filesystem commit, and `plugin_state.yaml` persistence onto `tokio::task::spawn_blocking`,
/// reading `jobs` / `plugins` snapshots between staging and commit under short async read locks
/// before acquiring a short write lock to register the assembled [`PluginBundle`](crate::plugin_manager::models::PluginBundle).
/// If state persistence fails, removes `target_dir` before returning the error.
///
/// # Purity
/// Imperative shell: performs blocking-pool ZIP/filesystem I/O, clock reads, async `RwLock`
/// synchronization, and error rollback around pure helpers in [`super::install_validator`],
/// [`super::state_planner`], and [`crate::plugin_manager::registry`].
pub(crate) async fn install_plugin_internal(
    archive_path: &Path,
    app_state: &crate::AppState,
) -> Result<PluginSummaryDto, PluginError> {
    let archive_path_owned = archive_path.to_path_buf();
    let configured_state_path = app_state.state_path.clone();

    let staged = run_blocking_io("Archive staging", move || {
        stage_plugin_archive(&archive_path_owned, configured_state_path)
    })
    .await?;

    let plugin_id = staged.contract.manifest.metadata.id.clone();
    let is_job_active = is_plugin_job_active(app_state, &plugin_id).await;
    let existing_reg_source = {
        let registry = app_state.plugins.read().await;
        registry.plugins.get(&plugin_id).map(|b| b.source.clone())
    };
    let now_iso = chrono::Utc::now().to_rfc3339();

    let bundle = run_blocking_io("Plugin install commit", move || {
        commit_staged_plugin(
            staged,
            is_job_active,
            existing_reg_source.as_deref(),
            &now_iso,
        )
    })
    .await?;

    let summary = bundle.to_summary();

    // Short write lock to register the bundle only after state persistence succeeds
    let mut registry = app_state.plugins.write().await;
    registry.register(bundle);

    Ok(summary)
}

/// Internal helper for removing a user plugin and purging its state.
///
/// Snapshots active-job status, loads `plugin_state.yaml` on `spawn_blocking`, computes
/// a [`RemovalPlan`](super::state_planner::RemovalPlan) under a short read lock, deletes the
/// physical plugin directory and persists updated state on `spawn_blocking` without holding
/// registry locks, then removes the entry under a short write lock.
///
/// # Purity
/// Imperative shell: performs async `RwLock` synchronization, clock reads, blocking-pool
/// filesystem deletion, and atomic state persistence around pure [`plan_plugin_removal`].
pub(crate) async fn remove_plugin_internal(
    plugin_id: &str,
    app_state: &crate::AppState,
) -> Result<(), PluginError> {
    let is_job_active = is_plugin_job_active(app_state, plugin_id).await;

    let configured_state_path = app_state.state_path.clone();
    let (state_path, plugins_dir, store) = run_blocking_io("State load", move || {
        let state_path = resolve_state_path(configured_state_path);
        let store = load_plugin_state(&state_path).unwrap_or_default();
        let plugins_dir = plugins_dir_from_state_path(&state_path);
        Ok((state_path, plugins_dir, store))
    })
    .await?;

    let now_iso = chrono::Utc::now().to_rfc3339();
    let (has_bundle, plan) = {
        let registry = app_state.plugins.read().await;
        let has_bundle = registry.plugins.contains_key(plugin_id);
        let input = RemovalPlanInput {
            plugin_id,
            is_job_active,
            plugins_dir: &plugins_dir,
            now_iso: &now_iso,
        };
        let plan = plan_plugin_removal(&registry, &store, &input)?;
        (has_bundle, plan)
    };

    run_blocking_io("Plugin removal cleanup", move || {
        if plan.install_dir_to_remove.exists() {
            if has_bundle {
                std::fs::remove_dir_all(&plan.install_dir_to_remove).map_err(|e| {
                    PluginError::Io(format!("Failed to delete plugin directory: {}", e))
                })?;
            } else {
                let _ = std::fs::remove_dir_all(&plan.install_dir_to_remove);
            }
        }

        save_plugin_state(&state_path, &plan.updated_store)
    })
    .await?;

    let mut registry = app_state.plugins.write().await;
    registry.plugins.remove(plugin_id);

    Ok(())
}

/// Internal helper for validating and saving custom parameter overrides.
///
/// Snapshots plugin metadata under a short read lock, drops the lock, runs pure
/// [`validate_custom_parameters`], persists the new state computed by [`with_config_update`]
/// inside `tokio::task::spawn_blocking`, and finally updates the in-memory bundle under a
/// short write lock.
///
/// # Purity
/// Imperative shell: performs async `RwLock` synchronization, clock reads, and
/// blocking-pool atomic state persistence around pure [`validate_custom_parameters`]
/// and [`with_config_update`].
pub(crate) async fn update_plugin_config_internal(
    plugin_id: &str,
    custom_params: serde_json::Value,
    app_state: &crate::AppState,
) -> Result<(), PluginError> {
    let (version, source, enabled, parameters_raw) = {
        let registry = app_state.plugins.read().await;
        let bundle = registry
            .plugins
            .get(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        (
            bundle.manifest.metadata.version.clone(),
            plugin_source_from_label(&bundle.source),
            bundle.enabled,
            bundle.parameters_raw.clone(),
        )
    };

    validate_custom_parameters(&parameters_raw, &custom_params)?;

    let plugin_id_owned = plugin_id.to_string();
    let params_for_state = custom_params.clone();
    persist_state_update_blocking("Config persistence", app_state, move |store, now_iso| {
        let input = ConfigUpdateInput {
            plugin_id: &plugin_id_owned,
            version: &version,
            source,
            enabled,
            custom_params: &params_for_state,
        };
        with_config_update(store, &input, now_iso)
    })
    .await?;

    let mut registry = app_state.plugins.write().await;
    if let Some(bundle_mut) = registry.plugins.get_mut(plugin_id) {
        bundle_mut.custom_parameters = custom_params;
    }

    Ok(())
}
