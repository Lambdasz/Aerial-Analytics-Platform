use std::collections::HashMap;
use std::path::PathBuf;

use super::super::discovery_core::{with_healthcheck_state, HealthcheckStateInput};
use super::super::healthcheck_io::check_plugin_health_internal;
use super::super::index::PluginRegistry;
use super::fixtures::{mock_bundle, test_app_state};
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{
    CachedHealthcheck, PluginSource, PluginStateStore, PluginStats,
};

#[test]
fn test_with_healthcheck_state_creates_updates_and_preserves_original() {
    let initial_store = PluginStateStore {
        schema_version: 1,
        updated_at: "2026-01-01T00:00:00Z".to_string(),
        plugins: HashMap::new(),
    };

    let created_store = with_healthcheck_state(
        &initial_store,
        &HealthcheckStateInput {
            plugin_id: "rgb-exg",
            bundle_version: "1.2.3",
            source: PluginSource::Builtin,
            enabled: true,
            status: "healthy",
            error_msg: None,
            now_iso: "2026-02-01T10:00:00Z",
        },
    );

    // Original store must remain unchanged
    assert!(initial_store.plugins.is_empty());
    assert_eq!(initial_store.updated_at, "2026-01-01T00:00:00Z");

    // Created entry checks
    assert_eq!(created_store.updated_at, "2026-02-01T10:00:00Z");
    let created_record = created_store
        .plugins
        .get("rgb-exg")
        .expect("record created");
    assert_eq!(created_record.version, "1.2.3");
    assert_eq!(created_record.source, PluginSource::Builtin);
    assert!(created_record.enabled);
    assert_eq!(created_record.installed_at, "2026-02-01T10:00:00Z");
    assert_eq!(
        created_record.last_healthcheck,
        Some(CachedHealthcheck {
            status: "healthy".to_string(),
            checked_at: "2026-02-01T10:00:00Z".to_string(),
            message: None,
        })
    );

    // Prepare existing record with custom parameters and stats to verify preservation on update
    let mut store_with_existing = created_store.clone();
    if let Some(rec) = store_with_existing.plugins.get_mut("rgb-exg") {
        rec.custom_parameters = serde_json::json!({"threshold": 0.42});
        rec.stats = PluginStats {
            execution_count: 7,
            last_executed_at: Some("2026-02-01T11:00:00Z".to_string()),
        };
    }

    let updated_store = with_healthcheck_state(
        &store_with_existing,
        &HealthcheckStateInput {
            plugin_id: "rgb-exg",
            bundle_version: "2.0.0",
            source: PluginSource::User,
            enabled: false,
            status: "unhealthy",
            error_msg: Some("missing numpy"),
            now_iso: "2026-03-01T12:00:00Z",
        },
    );

    // Caller's store_with_existing must remain untouched
    assert_eq!(store_with_existing.updated_at, "2026-02-01T10:00:00Z");
    assert_eq!(
        store_with_existing
            .plugins
            .get("rgb-exg")
            .unwrap()
            .last_healthcheck
            .as_ref()
            .unwrap()
            .status,
        "healthy"
    );

    // Updated record updates last_healthcheck and preserves existing fields
    assert_eq!(updated_store.updated_at, "2026-03-01T12:00:00Z");
    let updated_record = updated_store.plugins.get("rgb-exg").expect("record exists");
    assert_eq!(updated_record.installed_at, "2026-02-01T10:00:00Z");
    assert_eq!(
        updated_record.custom_parameters,
        serde_json::json!({"threshold": 0.42})
    );
    assert_eq!(updated_record.stats.execution_count, 7);
    assert_eq!(
        updated_record.last_healthcheck,
        Some(CachedHealthcheck {
            status: "unhealthy".to_string(),
            checked_at: "2026-03-01T12:00:00Z".to_string(),
            message: Some("missing numpy".to_string()),
        })
    );
}

#[tokio::test]
async fn test_check_plugin_health_internal_missing_plugin() {
    let app_state = test_app_state(PluginRegistry::new(), None, PathBuf::from("/tmp"));

    let err = check_plugin_health_internal("missing-plugin", &app_state)
        .await
        .unwrap_err();
    assert!(matches!(err, PluginError::NotFound(_)));
}

#[tokio::test]
async fn test_check_plugin_health_updates_in_memory_bundle_status() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys, json
if "--healthcheck" in sys.argv:
    print(json.dumps({"status": "healthy"}))
    sys.exit(0)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-update-health");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();
    bundle.health_status = "unknown".to_string();

    let mut registry = PluginRegistry::new();
    registry.register(bundle);

    let app_state = test_app_state(registry, None, PathBuf::from("/tmp"));

    let res = check_plugin_health_internal("test-update-health", &app_state).await;
    assert!(res.is_ok());
    assert_eq!(res.unwrap().status, "healthy");

    let reg = app_state.plugins.read().await;
    assert_eq!(
        reg.plugins.get("test-update-health").unwrap().health_status,
        "healthy"
    );
}

#[tokio::test]
async fn test_check_plugin_health_flushes_to_state_store() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys, json
if "--healthcheck" in sys.argv:
    print(json.dumps({"status": "healthy"}))
    sys.exit(0)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-health-persist");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let mut registry = PluginRegistry::new();
    registry.register(bundle);

    let state_path = temp_dir.path().join("plugin_state.yaml");
    let app_state = test_app_state(registry, Some(state_path.clone()), PathBuf::from("/tmp"));

    let res = check_plugin_health_internal("test-health-persist", &app_state).await;
    assert!(res.is_ok());

    assert!(
        state_path.exists(),
        "State file must exist after health check"
    );
    let store = crate::plugin_manager::lifecycle::load_plugin_state(&state_path).unwrap();
    let record = store
        .plugins
        .get("test-health-persist")
        .expect("record should exist");
    let hc = record
        .last_healthcheck
        .as_ref()
        .expect("last_healthcheck should be set");
    assert_eq!(hc.status, "healthy");
}
