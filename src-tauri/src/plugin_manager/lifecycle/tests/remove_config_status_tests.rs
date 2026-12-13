use std::path::PathBuf;

use tempfile::tempdir;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::lifecycle::state_io::load_plugin_state;
use crate::plugin_manager::lifecycle::{
    install_plugin_internal, remove_plugin_internal, set_plugin_status_internal,
    update_plugin_config_internal,
};

use super::fixtures::{
    create_test_app_state, create_valid_zip_archive, insert_running_job, make_bundle, mock_bundle,
    sample_parameters_schema, test_app_state,
};

#[tokio::test]
async fn test_set_plugin_status_updates_registry_and_flushes_state_file() {
    let temp_dir = tempdir().unwrap();
    let state_path = temp_dir.path().join("plugin_state.yaml");
    let app_state = create_test_app_state(temp_dir.path());

    {
        let mut registry = app_state.plugins.write().await;
        registry.register(make_bundle("test-plugin", temp_dir.path().to_path_buf()));
    }

    let res = set_plugin_status_internal("test-plugin", false, &app_state).await;
    assert!(res.is_ok());

    // In-memory check
    let reg = app_state.plugins.read().await;
    assert!(!reg.get_details("test-plugin").unwrap().enabled);
    drop(reg);

    // On-disk check
    assert!(
        state_path.exists(),
        "State file must exist after set_plugin_status"
    );
    let store = load_plugin_state(&state_path).unwrap();
    assert!(!store.plugins.get("test-plugin").unwrap().enabled);

    // Re-enable
    let res2 = set_plugin_status_internal("test-plugin", true, &app_state).await;
    assert!(res2.is_ok());

    let reg2 = app_state.plugins.read().await;
    assert!(reg2.get_details("test-plugin").unwrap().enabled);
    drop(reg2);

    let store2 = load_plugin_state(&state_path).unwrap();
    assert!(store2.plugins.get("test-plugin").unwrap().enabled);
}

#[tokio::test]
async fn test_set_plugin_status_missing_plugin_returns_not_found() {
    let app_state = test_app_state(None, PathBuf::from("/tmp"));

    let res = set_plugin_status_internal("missing-plugin", false, &app_state).await;
    assert!(matches!(res, Err(PluginError::NotFound(_))));
}

#[tokio::test]
async fn test_remove_user_plugin_success() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("plugin.zip");
    create_valid_zip_archive(&zip_path, "removable-plugin");

    // Install first
    let _ = install_plugin_internal(&zip_path, &app_state)
        .await
        .unwrap();
    let target_dir = temp_dir.path().join("removable-plugin");
    assert!(target_dir.exists());

    // Remove
    let remove_res = remove_plugin_internal("removable-plugin", &app_state).await;
    assert!(remove_res.is_ok());

    // Assert directory deleted
    assert!(!target_dir.exists());

    // Assert removed from registry
    let reg = app_state.plugins.read().await;
    assert!(!reg.plugins.contains_key("removable-plugin"));
    drop(reg);

    // Assert purged from state store
    let state_path = temp_dir.path().join("plugin_state.yaml");
    let store = load_plugin_state(&state_path).unwrap();
    assert!(!store.plugins.contains_key("removable-plugin"));
}

#[tokio::test]
async fn test_remove_preexisting_plugin_with_legacy_source_state_succeeds() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let plugin_dir = temp_dir.path().join("legacy-plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(plugin_dir.join("marker.txt"), b"ok").unwrap();

    let state_path = temp_dir.path().join("plugin_state.yaml");
    std::fs::write(
        &state_path,
        "schema_version: 1\nupdated_at: \"2026-10-01T00:00:00Z\"\nplugins:\n  legacy-plugin:\n    version: \"1.0.0\"\n    source: builtin\n    enabled: true\n    installed_at: \"2026-10-01T00:00:00Z\"\n",
    )
    .unwrap();

    {
        let mut reg = app_state.plugins.write().await;
        reg.register(make_bundle("legacy-plugin", plugin_dir.clone()));
    }

    remove_plugin_internal("legacy-plugin", &app_state)
        .await
        .expect("any installed plugin must be uninstallable");

    assert!(!plugin_dir.exists());
    let reg = app_state.plugins.read().await;
    assert!(!reg.plugins.contains_key("legacy-plugin"));
    let store = load_plugin_state(&state_path).unwrap();
    assert!(!store.plugins.contains_key("legacy-plugin"));
}

#[tokio::test]
async fn test_remove_plugin_running_job_rejected() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());

    // Register user plugin
    {
        let mut reg = app_state.plugins.write().await;
        reg.register(make_bundle(
            "busy-user-plugin",
            temp_dir.path().join("busy-user-plugin"),
        ));
    }

    insert_running_job(&app_state, "job-123", "busy-user-plugin").await;

    let res = remove_plugin_internal("busy-user-plugin", &app_state).await;
    assert!(matches!(res, Err(PluginError::ExecutionError(_))));
}

#[tokio::test]
async fn test_remove_nonexistent_plugin_returns_not_found() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let res = remove_plugin_internal("ghost-plugin", &app_state).await;
    assert!(matches!(res, Err(PluginError::NotFound(_))));
}

#[tokio::test]
async fn test_remove_plugin_invalid_id_path_traversal_rejected() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let res = remove_plugin_internal("../../etc/passwd", &app_state).await;
    assert!(matches!(res, Err(PluginError::NotFound(_))));
}

#[tokio::test]
async fn test_update_plugin_config_success() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());

    // Register plugin with parameters
    {
        let mut reg = app_state.plugins.write().await;
        reg.register(mock_bundle(
            "config-plugin",
            temp_dir.path().join("config-plugin"),
            sample_parameters_schema(),
        ));
    }

    let custom_params = serde_json::json!({
        "threshold": 0.85,
        "mode": "ACCURATE"
    });

    let res =
        update_plugin_config_internal("config-plugin", custom_params.clone(), &app_state).await;
    assert!(res.is_ok());

    // Check state file on disk
    let state_path = temp_dir.path().join("plugin_state.yaml");
    let store = load_plugin_state(&state_path).unwrap();
    let rec = store.plugins.get("config-plugin").unwrap();
    assert_eq!(rec.custom_parameters["threshold"], 0.85);
    assert_eq!(rec.custom_parameters["mode"], "ACCURATE");

    // Check in-memory bundle updated as well
    let reg = app_state.plugins.read().await;
    let in_memory = reg.plugins.get("config-plugin").unwrap();
    assert_eq!(in_memory.custom_parameters["threshold"], 0.85);
    assert_eq!(in_memory.custom_parameters["mode"], "ACCURATE");

    // Also check get_details reflects custom_parameters
    let details = reg.get_details("config-plugin").unwrap();
    assert_eq!(details.custom_parameters["threshold"], 0.85);
    assert_eq!(details.custom_parameters["mode"], "ACCURATE");
}

#[tokio::test]
async fn test_update_plugin_config_missing_plugin_returns_not_found() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let res = update_plugin_config_internal(
        "missing-plugin",
        serde_json::json!({"foo": "bar"}),
        &app_state,
    )
    .await;
    assert!(matches!(res, Err(PluginError::NotFound(_))));
}

#[tokio::test]
async fn test_update_plugin_config_invalid_parameter_rejected() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());

    // Register plugin
    {
        let mut reg = app_state.plugins.write().await;
        reg.register(mock_bundle(
            "strict-plugin",
            temp_dir.path().join("strict-plugin"),
            sample_parameters_schema(),
        ));
    }

    // 1. Unknown param
    let res1 = update_plugin_config_internal(
        "strict-plugin",
        serde_json::json!({"unknown_param": 10}),
        &app_state,
    )
    .await;
    assert!(matches!(res1, Err(PluginError::SubcontractInvalid { .. })));

    // 2. Number exceeds max
    let res2 = update_plugin_config_internal(
        "strict-plugin",
        serde_json::json!({"threshold": 1.5}),
        &app_state,
    )
    .await;
    assert!(matches!(res2, Err(PluginError::SubcontractInvalid { .. })));

    // 3. Number below min
    let res3 = update_plugin_config_internal(
        "strict-plugin",
        serde_json::json!({"threshold": -0.1}),
        &app_state,
    )
    .await;
    assert!(matches!(res3, Err(PluginError::SubcontractInvalid { .. })));

    // 4. Invalid select option
    let res4 = update_plugin_config_internal(
        "strict-plugin",
        serde_json::json!({"mode": "ULTRA_FAST"}),
        &app_state,
    )
    .await;
    assert!(matches!(res4, Err(PluginError::SubcontractInvalid { .. })));

    // 5. Wrong type (string for number)
    let res5 = update_plugin_config_internal(
        "strict-plugin",
        serde_json::json!({"threshold": "not_a_number"}),
        &app_state,
    )
    .await;
    assert!(matches!(res5, Err(PluginError::SubcontractInvalid { .. })));
}
