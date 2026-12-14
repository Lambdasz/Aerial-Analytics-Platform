//! # Domain 2 (Pure Core): Lifecycle State Transitions & Removal Planners
//!
//! Pure immutable state transitions over [`PluginStateStore`] and
//! [`PluginRegistry`], plus deterministic removal planning. Performs zero I/O,
//! clock reads, or state mutation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{
    is_valid_plugin_id, PluginBundle, PluginStateRecord, PluginStateStore,
};
use crate::plugin_manager::registry::PluginRegistry;

/// Returns a new [`PluginStateStore`] with the plugin's enabled status updated.
///
/// Inserts a new [`PluginStateRecord`] when `plugin_id` is absent, or updates
/// `enabled` on the existing record while preserving `installed_at`, `version`,
/// `custom_parameters`, and `stats`.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the
/// caller's value, performs no I/O, and reads no system clock (`now_iso` is explicit).
pub(super) fn with_status_update(
    store: &PluginStateStore,
    plugin_id: &str,
    enabled: bool,
    version: &str,
    now_iso: &str,
) -> PluginStateStore {
    store.with_updated_record(
        plugin_id,
        now_iso,
        || PluginStateRecord::new_default(version, enabled, now_iso),
        |record| record.enabled = enabled,
    )
}

/// Borrowed metadata for one plugin in [`with_bulk_status_update`].
#[derive(Debug, Clone)]
pub(super) struct BulkStatusItem<'a> {
    pub plugin_id: &'a str,
    pub version: &'a str,
}

/// Returns a new [`PluginStateStore`] with `enabled` updated for every plugin in `items`.
///
/// Inserts a default [`PluginStateRecord`] for any absent plugin and updates
/// `enabled` on existing records while preserving `installed_at`, `version`,
/// `last_healthcheck`, `custom_parameters`, and `stats`.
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
    // Iterate in reverse so the first occurrence wins if `items` contains duplicates.
    let requested: HashMap<&str, &str> = items
        .iter()
        .rev()
        .map(|item| (item.plugin_id, item.version))
        .collect();

    let updated_existing = store.plugins.iter().map(|(id, record)| {
        let next_record = if requested.contains_key(id.as_str()) {
            PluginStateRecord {
                enabled,
                ..record.clone()
            }
        } else {
            record.clone()
        };
        (id.clone(), next_record)
    });

    let inserted_new = requested
        .iter()
        .filter(|(id, _)| !store.plugins.contains_key(**id))
        .map(|(id, version)| {
            (
                (*id).to_string(),
                PluginStateRecord::new_default(version, enabled, now_iso),
            )
        });

    PluginStateStore {
        schema_version: store.schema_version,
        updated_at: now_iso.to_string(),
        plugins: updated_existing.chain(inserted_new).collect(),
    }
}

/// Returns a new [`PluginStateStore`] recording a plugin installation or reinstall.
///
/// Inserts a new [`PluginStateRecord`] when `plugin_id` is absent, or updates
/// `version` and `enabled = true` while preserving existing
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
        || PluginStateRecord::new_default(version, true, now_iso),
        |record| {
            record.version = version.to_string();
            record.enabled = true;
        },
    )
}

/// Borrowed input fields for [`with_config_update`].
#[derive(Debug, Clone)]
pub(super) struct ConfigUpdateInput<'a> {
    pub plugin_id: &'a str,
    pub version: &'a str,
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
        || PluginStateRecord::new_default(input.version, input.enabled, now_iso),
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
    PluginStateStore {
        schema_version: store.schema_version,
        updated_at: now_iso.to_string(),
        plugins: store
            .plugins
            .iter()
            .filter(|(id, _)| id.as_str() != plugin_id)
            .map(|(id, record)| (id.clone(), record.clone()))
            .collect(),
    }
}

/// Applies one optional persisted [`PluginStateRecord`] onto a discovered [`PluginBundle`].
fn apply_record_to_bundle(
    bundle: &PluginBundle,
    record: Option<&PluginStateRecord>,
) -> PluginBundle {
    let Some(record) = record else {
        return bundle.clone();
    };
    let health_status = record
        .last_healthcheck
        .as_ref()
        .map_or_else(|| bundle.health_status.clone(), |hc| hc.status.clone());
    PluginBundle {
        enabled: record.enabled,
        health_status,
        custom_parameters: record.custom_parameters.clone(),
        ..bundle.clone()
    }
}

/// Returns a new [`PluginRegistry`] with persisted state records applied to matching bundles.
///
/// Updates `enabled`, `health_status` (when `last_healthcheck` is present),
/// and `custom_parameters` for every plugin present in both `registry` and `store`.
///
/// # Purity
/// Pure immutable projection; clones `&PluginRegistry` without mutating the caller's
/// value and performs no I/O.
///
/// # Complexity
/// Time and Space: `O(n)` average for mapping `n` registered bundles with `O(1)` hash lookup in `store`.
pub(crate) fn with_applied_state(
    registry: &PluginRegistry,
    store: &PluginStateStore,
) -> PluginRegistry {
    let plugins = registry
        .plugins
        .iter()
        .map(|(id, bundle)| {
            (
                id.clone(),
                apply_record_to_bundle(bundle, store.plugins.get(id)),
            )
        })
        .collect();
    PluginRegistry { plugins }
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
/// `registry` or `store`, resolves the installation directory (`bundle.install_path`
/// if registered, otherwise `plugins_dir.join(plugin_id)`), and computes
/// `with_removed_plugin(store, plugin_id, now_iso)`.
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

    let install_dir_to_remove = bundle_opt
        .map(|b| b.install_path.clone())
        .unwrap_or_else(|| input.plugins_dir.join(input.plugin_id));

    let updated_store = with_removed_plugin(store, input.plugin_id, input.now_iso);

    Ok(RemovalPlan {
        install_dir_to_remove,
        updated_store,
    })
}
