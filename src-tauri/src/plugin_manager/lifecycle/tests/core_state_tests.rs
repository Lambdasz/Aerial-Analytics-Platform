use std::path::PathBuf;

use crate::plugin_manager::lifecycle::state_planner::{
    with_applied_state, with_bulk_status_update, with_config_update, with_install_update,
    with_removed_plugin, with_status_update, BulkStatusItem, ConfigUpdateInput,
};
use crate::plugin_manager::models::{
    CachedHealthcheck, PluginSource, PluginStateRecord, PluginStats,
};
use crate::plugin_manager::registry::PluginRegistry;

use super::fixtures::{empty_store, make_bundle};

#[test]
fn test_with_install_update_pure() {
    let original = empty_store();
    let now_iso = "2026-11-02T12:00:00Z";

    let next = with_install_update(&original, "my-plugin", "1.2.3", now_iso);

    assert!(original.plugins.is_empty());
    assert_eq!(original.updated_at, "2026-11-01T00:00:00Z");

    assert_eq!(next.updated_at, now_iso);
    let record = next.plugins.get("my-plugin").expect("record must exist");
    assert_eq!(record.version, "1.2.3");
    assert_eq!(record.source, PluginSource::User);
    assert!(record.enabled);
    assert_eq!(record.installed_at, now_iso);

    // Reinstall updates version and preserves installed_at + custom_parameters
    let mut with_custom = next.clone();
    with_custom
        .plugins
        .get_mut("my-plugin")
        .unwrap()
        .custom_parameters = serde_json::json!({"threshold": 0.7});
    let reinstall_iso = "2026-11-05T09:00:00Z";
    let reinstalled = with_install_update(&with_custom, "my-plugin", "2.0.0", reinstall_iso);

    let rec2 = reinstalled.plugins.get("my-plugin").unwrap();
    assert_eq!(rec2.version, "2.0.0");
    assert_eq!(rec2.installed_at, now_iso);
    assert_eq!(rec2.custom_parameters["threshold"], 0.7);
    assert_eq!(
        with_custom.plugins.get("my-plugin").unwrap().version,
        "1.2.3"
    );
}

#[test]
fn test_with_status_update_insert_new_record_pure() {
    let original = empty_store();
    let now_iso = "2026-11-03T01:00:00Z";

    let next = with_status_update(
        &original,
        "new-plugin",
        false,
        "2.0.0",
        PluginSource::Builtin,
        now_iso,
    );

    assert!(original.plugins.is_empty());
    assert_eq!(next.updated_at, now_iso);
    let record = next.plugins.get("new-plugin").expect("record must exist");
    assert_eq!(record.version, "2.0.0");
    assert_eq!(record.source, PluginSource::Builtin);
    assert!(!record.enabled);
    assert_eq!(record.installed_at, now_iso);
}

#[test]
fn test_with_status_update_update_existing_record_pure() {
    let initial_iso = "2026-11-01T00:00:00Z";
    let installed = with_install_update(&empty_store(), "toggle-plugin", "1.0.0", initial_iso);
    assert!(installed.plugins.get("toggle-plugin").unwrap().enabled);

    let update_iso = "2026-11-03T01:30:00Z";
    let toggled = with_status_update(
        &installed,
        "toggle-plugin",
        false,
        "1.0.0",
        PluginSource::User,
        update_iso,
    );

    // Original remains enabled
    assert!(installed.plugins.get("toggle-plugin").unwrap().enabled);

    assert_eq!(toggled.updated_at, update_iso);
    let record = toggled
        .plugins
        .get("toggle-plugin")
        .expect("record must exist");
    assert_eq!(record.version, "1.0.0");
    assert_eq!(record.source, PluginSource::User);
    assert!(!record.enabled);
    assert_eq!(record.installed_at, initial_iso);
}

#[test]
fn test_with_config_update_inserts_updates_and_preserves_original() {
    let original = empty_store();
    let params_v1 = serde_json::json!({ "threshold": 0.4 });
    let t1 = "2026-11-04T10:00:00Z";

    let created = with_config_update(
        &original,
        &ConfigUpdateInput {
            plugin_id: "cfg-plugin",
            version: "1.0.0",
            source: PluginSource::User,
            enabled: true,
            custom_params: &params_v1,
        },
        t1,
    );

    assert!(original.plugins.is_empty());
    assert_eq!(created.updated_at, t1);
    let rec1 = created.plugins.get("cfg-plugin").unwrap();
    assert_eq!(rec1.custom_parameters, params_v1);
    assert_eq!(rec1.installed_at, t1);
    assert_eq!(rec1.source, PluginSource::User);

    let params_v2 = serde_json::json!({ "threshold": 0.9 });
    let t2 = "2026-11-04T11:00:00Z";
    let updated = with_config_update(
        &created,
        &ConfigUpdateInput {
            plugin_id: "cfg-plugin",
            version: "2.0.0",
            source: PluginSource::Builtin,
            enabled: false,
            custom_params: &params_v2,
        },
        t2,
    );

    assert_eq!(
        created.plugins.get("cfg-plugin").unwrap().custom_parameters,
        params_v1
    );
    let rec2 = updated.plugins.get("cfg-plugin").unwrap();
    assert_eq!(rec2.custom_parameters, params_v2);
    assert_eq!(rec2.installed_at, t1);
    assert_eq!(rec2.version, "1.0.0");
    assert_eq!(updated.updated_at, t2);
}

#[test]
fn test_with_removed_plugin_pure() {
    let store = with_install_update(&empty_store(), "to-remove", "1.0.0", "2026-11-01T00:00:00Z");
    let store = with_install_update(&store, "to-keep", "1.0.0", "2026-11-01T00:00:00Z");

    let t_rm = "2026-11-06T08:00:00Z";
    let after = with_removed_plugin(&store, "to-remove", t_rm);

    assert!(store.plugins.contains_key("to-remove"));
    assert!(!after.plugins.contains_key("to-remove"));
    assert!(after.plugins.contains_key("to-keep"));
    assert_eq!(after.updated_at, t_rm);

    // Removing an absent plugin still returns a fresh store with updated timestamp
    let t_absent = "2026-11-06T09:00:00Z";
    let after_absent = with_removed_plugin(&after, "missing", t_absent);
    assert_eq!(after_absent.updated_at, t_absent);
    assert!(after_absent.plugins.contains_key("to-keep"));
}

#[test]
fn test_with_applied_state_pure() {
    let mut registry = PluginRegistry::new();
    registry.register(make_bundle(
        "alpha",
        "builtin",
        PathBuf::from("/plugins/alpha"),
    ));
    registry.register(make_bundle("beta", "user", PathBuf::from("/plugins/beta")));

    let mut store = empty_store();
    store.plugins.insert(
        "alpha".to_string(),
        PluginStateRecord {
            version: "1.0.0".to_string(),
            source: PluginSource::User,
            enabled: false,
            installed_at: "2026-11-01T00:00:00Z".to_string(),
            last_healthcheck: Some(CachedHealthcheck {
                status: "healthy".to_string(),
                checked_at: "2026-11-02T00:00:00Z".to_string(),
                message: None,
            }),
            custom_parameters: serde_json::json!({"threshold": 0.33}),
            stats: PluginStats::default(),
        },
    );
    store.plugins.insert(
        "orphan".to_string(),
        PluginStateRecord {
            version: "1.0.0".to_string(),
            source: PluginSource::User,
            enabled: true,
            installed_at: "2026-11-01T00:00:00Z".to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({}),
            stats: PluginStats::default(),
        },
    );

    let applied = with_applied_state(&registry, &store);

    // Original registry is unmutated
    let orig_alpha = registry.plugins.get("alpha").unwrap();
    assert!(orig_alpha.enabled);
    assert_eq!(orig_alpha.source, "builtin");
    assert_eq!(orig_alpha.health_status, "unknown");

    // Applied registry reflects persisted record
    let next_alpha = applied.plugins.get("alpha").unwrap();
    assert!(!next_alpha.enabled);
    assert_eq!(next_alpha.source, "user");
    assert_eq!(next_alpha.health_status, "healthy");
    assert_eq!(next_alpha.custom_parameters["threshold"], 0.33);

    // Unmatched bundle stays intact; orphan state entry is ignored
    let next_beta = applied.plugins.get("beta").unwrap();
    assert!(next_beta.enabled);
    assert!(!applied.plugins.contains_key("orphan"));
}

#[test]
fn test_with_bulk_status_update_pure_preserves_existing_and_inserts_new() {
    let t0 = "2026-11-01T00:00:00Z";
    let base = with_config_update(
        &empty_store(),
        &ConfigUpdateInput {
            plugin_id: "existing-plugin",
            version: "1.0.0",
            source: PluginSource::Builtin,
            enabled: true,
            custom_params: &serde_json::json!({ "threshold": 0.42 }),
        },
        t0,
    );

    let t1 = "2026-11-08T10:00:00Z";
    let items = vec![
        BulkStatusItem {
            plugin_id: "existing-plugin",
            version: "2.0.0",
            source: PluginSource::User,
        },
        BulkStatusItem {
            plugin_id: "brand-new-plugin",
            version: "0.5.0",
            source: PluginSource::User,
        },
    ];

    let next = with_bulk_status_update(&base, &items, false, t1);

    // Caller's store stays immutable
    assert!(base.plugins["existing-plugin"].enabled);
    assert!(!base.plugins.contains_key("brand-new-plugin"));
    assert_eq!(base.updated_at, t0);

    // Existing record updated in-place while preserving prior fields
    assert_eq!(next.updated_at, t1);
    let existing = &next.plugins["existing-plugin"];
    assert!(!existing.enabled);
    assert_eq!(existing.version, "1.0.0");
    assert_eq!(existing.source, PluginSource::Builtin);
    assert_eq!(existing.installed_at, t0);
    assert_eq!(existing.custom_parameters["threshold"], 0.42);

    // Absent record inserted with default values
    let inserted = &next.plugins["brand-new-plugin"];
    assert!(!inserted.enabled);
    assert_eq!(inserted.version, "0.5.0");
    assert_eq!(inserted.source, PluginSource::User);
    assert_eq!(inserted.installed_at, t1);
}
