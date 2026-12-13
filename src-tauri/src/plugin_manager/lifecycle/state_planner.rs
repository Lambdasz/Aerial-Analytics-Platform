//! # Domain 2 (Pure Core): Lifecycle State Transitions & Removal Planners
//!
//! Pure immutable state transitions over [`PluginStateStore`] and
//! [`PluginRegistry`], plus deterministic removal planning. Performs zero I/O,
//! clock reads, or state mutation.

use std::path::{Path, PathBuf};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{
    is_valid_plugin_id, PluginSource, PluginStateRecord, PluginStateStore,
};
use crate::plugin_manager::registry::PluginRegistry;

/// Returns a new [`PluginStateStore`] with the plugin's enabled status updated.
///
/// Inserts a new [`PluginStateRecord`] when `plugin_id` is absent, or updates
/// `enabled` on the existing record while preserving `installed_at`, `version`,
/// `source`, `custom_parameters`, and `stats`.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
pub(super) fn with_status_update(
    store: &PluginStateStore,
    plugin_id: &str,
    enabled: bool,
    version: &str,
    source: PluginSource,
    now_iso: &str,
) -> PluginStateStore {
    store.with_updated_record(
        plugin_id,
        now_iso,
        || PluginStateRecord::new_default(version, source, enabled, now_iso),
        |record| record.enabled = enabled,
    )
}

/// Borrowed metadata for one plugin in [`with_bulk_status_update`].
#[derive(Debug, Clone)]
pub(super) struct BulkStatusItem<'a> {
    pub plugin_id: &'a str,
    pub version: &'a str,
    pub source: PluginSource,
}

/// Returns a new [`PluginStateStore`] with `enabled` updated for every plugin in `items`.
///
/// Inserts a default [`PluginStateRecord`] for any absent plugin and updates
/// `enabled` on existing records while preserving `installed_at`, `version`,
/// `source`, `last_healthcheck`, `custom_parameters`, and `stats`.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
///
/// # Complexity
/// Time and Space: `O(s + k)` where `s` is existing stored records and `k` is `items.len()`.
pub(super) fn with_bulk_status_update(
    store: &PluginStateStore,
    items: &[BulkStatusItem<'_>],
    enabled: bool,
    now_iso: &str,
) -> PluginStateStore {
    let initial = PluginStateStore {
        updated_at: now_iso.to_string(),
        ..store.clone()
    };
    items.iter().fold(initial, |mut acc, item| {
        let record = acc
            .plugins
            .entry(item.plugin_id.to_string())
            .or_insert_with(|| {
                PluginStateRecord::new_default(item.version, item.source.clone(), enabled, now_iso)
            });
        record.enabled = enabled;
        acc
    })
}

/// Returns a new [`PluginStateStore`] recording a user plugin installation or reinstall.
///
/// Inserts a new [`PluginStateRecord`] when `plugin_id` is absent, or updates
/// `version`, `source = User`, and `enabled = true` while preserving existing
/// `installed_at`, `last_healthcheck`, `custom_parameters`, and `stats`.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
pub(super) fn with_install_update(
    store: &PluginStateStore,
    plugin_id: &str,
    version: &str,
    now_iso: &str,
) -> PluginStateStore {
    store.with_updated_record(
        plugin_id,
        now_iso,
        || PluginStateRecord::new_default(version, PluginSource::User, true, now_iso),
        |record| {
            record.version = version.to_string();
            record.source = PluginSource::User;
            record.enabled = true;
        },
    )
}

/// Borrowed input fields for [`with_config_update`].
#[derive(Debug, Clone)]
pub(super) struct ConfigUpdateInput<'a> {
    pub plugin_id: &'a str,
    pub version: &'a str,
    pub source: PluginSource,
    pub enabled: bool,
    pub custom_params: &'a serde_json::Value,
}

/// Returns a new [`PluginStateStore`] with updated `custom_parameters` for a plugin.
///
/// Inserts a new [`PluginStateRecord`] when `plugin_id` is absent, or updates
/// `custom_parameters` on the existing record while preserving its remaining fields.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
pub(super) fn with_config_update(
    store: &PluginStateStore,
    input: &ConfigUpdateInput<'_>,
    now_iso: &str,
) -> PluginStateStore {
    store.with_updated_record(
        input.plugin_id,
        now_iso,
        || {
            PluginStateRecord::new_default(
                input.version,
                input.source.clone(),
                input.enabled,
                now_iso,
            )
        },
        |record| record.custom_parameters = input.custom_params.clone(),
    )
}

/// Returns a new [`PluginStateStore`] with `plugin_id` removed and `updated_at` set.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
pub(super) fn with_removed_plugin(
    store: &PluginStateStore,
    plugin_id: &str,
    now_iso: &str,
) -> PluginStateStore {
    let mut next_store = store.clone();
    next_store.plugins.remove(plugin_id);
    next_store.updated_at = now_iso.to_string();
    next_store
}

/// Returns a new [`PluginRegistry`] with persisted state records applied to matching bundles.
///
/// Updates `enabled`, `source`, `health_status` (when `last_healthcheck` is present),
/// and `custom_parameters` for every plugin present in both `registry` and `store`.
///
/// # Purity
/// Pure immutable projection; clones `&PluginRegistry` without mutating the caller's
/// value and performs no I/O.
///
/// # Complexity
/// Time and Space: `O(n + s)` for cloning `n` registered bundles and applying `s` stored plugin records
/// (`O(1)` average hash lookup per record).
pub(super) fn with_applied_state(
    registry: &PluginRegistry,
    store: &PluginStateStore,
) -> PluginRegistry {
    let mut next_registry = registry.clone();
    for (id, record) in &store.plugins {
        if let Some(bundle) = next_registry.plugins.get_mut(id) {
            bundle.enabled = record.enabled;
            bundle.source = match record.source {
                PluginSource::Builtin => "builtin".to_string(),
                PluginSource::User => "user".to_string(),
            };
            if let Some(ref hc) = record.last_healthcheck {
                bundle.health_status = hc.status.clone();
            }
            bundle.custom_parameters = record.custom_parameters.clone();
        }
    }
    next_registry
}

/// Borrowed input fields for [`plan_plugin_removal`].
#[derive(Debug, Clone)]
pub(super) struct RemovalPlanInput<'a> {
    pub plugin_id: &'a str,
    pub is_job_active: bool,
    pub plugins_dir: &'a Path,
    pub now_iso: &'a str,
}

/// Pure execution plan produced by [`plan_plugin_removal`] for removing a user plugin.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RemovalPlan {
    pub install_dir_to_remove: PathBuf,
    pub updated_store: PluginStateStore,
}

/// Validates plugin removal preconditions and builds an immutable [`RemovalPlan`].
///
/// Checks ID format (`is_valid_plugin_id`), active job guard, presence in either
/// `registry` or `store`, builtin protection, resolves the installation directory
/// (`bundle.install_path` if registered, otherwise `plugins_dir.join(plugin_id)`),
/// and computes `with_removed_plugin(store, plugin_id, now_iso)`.
///
/// # Purity
/// Pure planner over immutable references; performs no filesystem deletion, state
/// mutation, or clock access.
///
/// # Complexity
/// Time and Space: `O(s)` to clone and update `store` (`s` persisted state records) after `O(1)`
/// registry/store hash lookups.
pub(super) fn plan_plugin_removal(
    registry: &PluginRegistry,
    store: &PluginStateStore,
    input: &RemovalPlanInput<'_>,
) -> Result<RemovalPlan, PluginError> {
    if !is_valid_plugin_id(input.plugin_id) {
        return Err(PluginError::NotFound(input.plugin_id.to_string()));
    }

    if input.is_job_active {
        return Err(PluginError::ExecutionError(format!(
            "Cannot remove plugin '{}' because it is currently executing a job",
            input.plugin_id
        )));
    }

    let bundle_opt = registry.plugins.get(input.plugin_id);
    let store_rec_opt = store.plugins.get(input.plugin_id);

    if bundle_opt.is_none() && store_rec_opt.is_none() {
        return Err(PluginError::NotFound(input.plugin_id.to_string()));
    }

    let is_builtin = bundle_opt
        .map(|b| b.source.as_str() == "builtin")
        .unwrap_or(false)
        || store_rec_opt
            .map(|r| r.source == PluginSource::Builtin)
            .unwrap_or(false);

    if is_builtin {
        return Err(PluginError::SecurityViolation(format!(
            "Cannot remove builtin plugin '{}'",
            input.plugin_id
        )));
    }

    let install_dir_to_remove = bundle_opt
        .map(|b| b.install_path.clone())
        .unwrap_or_else(|| input.plugins_dir.join(input.plugin_id));

    let updated_store = with_removed_plugin(store, input.plugin_id, input.now_iso);

    Ok(RemovalPlan {
        install_dir_to_remove,
        updated_store,
    })
}
