use std::path::PathBuf;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::lifecycle::state_planner::{plan_plugin_removal, RemovalPlanInput};
use crate::plugin_manager::models::{PluginStateRecord, PluginStats};
use crate::plugin_manager::registry::PluginRegistry;

use super::fixtures::{empty_store, make_bundle};

#[test]
fn test_plan_plugin_removal_error_and_success_paths() {
    let plugins_dir = PathBuf::from("/app/plugins");
    let now_iso = "2026-11-07T12:00:00Z";

    let mut registry = PluginRegistry::new();
    registry.register(make_bundle("reg-only", plugins_dir.join("reg-only")));
    registry.register(make_bundle(
        "user-reg",
        PathBuf::from("/custom/path/user-reg"),
    ));

    let mut store = empty_store();
    store.plugins.insert(
        "user-reg".to_string(),
        PluginStateRecord {
            version: "1.0.0".to_string(),
            enabled: true,
            installed_at: "2026-11-01T00:00:00Z".to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({}),
            stats: PluginStats::default(),
        },
    );
    store.plugins.insert(
        "user-store-only".to_string(),
        PluginStateRecord {
            version: "1.0.0".to_string(),
            enabled: true,
            installed_at: "2026-11-01T00:00:00Z".to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({}),
            stats: PluginStats::default(),
        },
    );

    // 1. Invalid ID -> NotFound
    let err_invalid = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "../../etc/passwd",
            is_job_active: false,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .unwrap_err();
    assert!(matches!(err_invalid, PluginError::NotFound(_)));

    // 2. Active job -> ExecutionError
    let err_busy = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "user-reg",
            is_job_active: true,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .unwrap_err();
    assert!(matches!(err_busy, PluginError::ExecutionError(_)));

    // 3. Not found in both registry and store -> NotFound
    let err_missing = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "ghost-plugin",
            is_job_active: false,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .unwrap_err();
    assert!(matches!(err_missing, PluginError::NotFound(_)));

    // 4. Registered without state record -> still removable via bundle.install_path
    let plan_reg_only = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "reg-only",
            is_job_active: false,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .expect("registered plugin without state record should plan removal");
    assert_eq!(
        plan_reg_only.install_dir_to_remove,
        plugins_dir.join("reg-only")
    );

    // 5. Success when registered -> uses bundle.install_path
    let plan_reg = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "user-reg",
            is_job_active: false,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .expect("registered plugin should plan removal");
    assert_eq!(
        plan_reg.install_dir_to_remove,
        PathBuf::from("/custom/path/user-reg")
    );
    assert!(!plan_reg.updated_store.plugins.contains_key("user-reg"));
    assert_eq!(plan_reg.updated_store.updated_at, now_iso);
    assert!(store.plugins.contains_key("user-reg"));

    // 6. Success when store-only -> falls back to plugins_dir.join(plugin_id)
    let plan_store = plan_plugin_removal(
        &registry,
        &store,
        &RemovalPlanInput {
            plugin_id: "user-store-only",
            is_job_active: false,
            plugins_dir: &plugins_dir,
            now_iso,
        },
    )
    .expect("store-only plugin should plan removal");
    assert_eq!(
        plan_store.install_dir_to_remove,
        plugins_dir.join("user-store-only")
    );
    assert!(!plan_store
        .updated_store
        .plugins
        .contains_key("user-store-only"));
}
