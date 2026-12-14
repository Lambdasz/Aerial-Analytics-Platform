use std::io::Write;

use tempfile::tempdir;
use zip::write::SimpleFileOptions;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::lifecycle::install_plugin_internal;
use crate::plugin_manager::lifecycle::state_io::load_plugin_state;

use super::fixtures::{
    create_legacy_json_zip_archive, create_test_app_state, create_valid_nested_zip_archive,
    create_valid_zip_archive, insert_running_job,
};

#[tokio::test]
async fn test_install_plugin_success() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("user-plugin.zip");
    create_valid_zip_archive(&zip_path, "user-test-plugin");

    let summary = install_plugin_internal(&zip_path, &app_state)
        .await
        .expect("installation should succeed");
    assert_eq!(summary.id, "user-test-plugin");
    assert!(summary.enabled);

    // Registry verification
    let registry = app_state.plugins.read().await;
    let details = registry.get_details("user-test-plugin").unwrap();
    assert!(details.enabled);
    drop(registry);

    // Filesystem verification
    let target_dir = temp_dir.path().join("user-test-plugin");
    assert!(target_dir.join("plugin.yaml").exists());
    assert!(target_dir.join("main.py").exists());

    // State persistence verification
    let state_path = temp_dir.path().join("plugin_state.yaml");
    let store = load_plugin_state(&state_path).unwrap();
    let rec = store.plugins.get("user-test-plugin").unwrap();
    assert!(rec.enabled);
}

#[tokio::test]
async fn test_install_plugin_nested_dir_success() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("nested-plugin.zip");
    create_valid_nested_zip_archive(&zip_path, "wrapped-folder", "nested-test-plugin");

    let summary = install_plugin_internal(&zip_path, &app_state)
        .await
        .expect("nested plugin.yaml installation should succeed");
    assert_eq!(summary.id, "nested-test-plugin");
    assert!(summary.enabled);

    let target_dir = temp_dir.path().join("nested-test-plugin");
    assert!(target_dir.join("plugin.yaml").exists());
    assert!(target_dir.join("main.py").exists());

    let state_path = temp_dir.path().join("plugin_state.yaml");
    let store = load_plugin_state(&state_path).unwrap();
    assert!(store.plugins.contains_key("nested-test-plugin"));
}

#[tokio::test]
async fn test_install_plugin_rejects_legacy_manifest_json_only_zip() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("legacy-json-only.zip");
    create_legacy_json_zip_archive(&zip_path, "legacy-json-plugin");

    let err = install_plugin_internal(&zip_path, &app_state)
        .await
        .unwrap_err();
    match err {
        PluginError::ManifestInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected ManifestInvalid for plugin.yaml, got {:?}", other),
    }

    assert!(!temp_dir.path().join("legacy-json-plugin").exists());
    let entries: Vec<_> = std::fs::read_dir(temp_dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["legacy-json-only.zip"]);
}

#[tokio::test]
async fn test_install_plugin_zip_slip_rejected() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("malicious.zip");

    {
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file("../evil.sh", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"malicious").unwrap();
        writer.finish().unwrap();
    }

    let res = install_plugin_internal(&zip_path, &app_state).await;
    assert!(res.is_err());
    match res.unwrap_err() {
        PluginError::SecurityViolation(msg) => {
            assert!(msg.contains("Zip-Slip") || msg.contains("escapes"));
        }
        other => panic!("Expected SecurityViolation, got {:?}", other),
    }

    // Verify zero disk remnants
    assert!(!temp_dir.path().join("evil.sh").exists());
}

#[tokio::test]
async fn test_install_plugin_overwrites_existing_plugin_when_idle() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("first.zip");
    create_valid_zip_archive(&zip_path, "replaceable-plugin");

    install_plugin_internal(&zip_path, &app_state)
        .await
        .expect("initial install should succeed");

    let target_dir = temp_dir.path().join("replaceable-plugin");
    std::fs::write(target_dir.join("stale.txt"), b"old file").unwrap();

    let overwrite_zip = temp_dir.path().join("overwrite.zip");
    create_valid_zip_archive(&overwrite_zip, "replaceable-plugin");
    let summary = install_plugin_internal(&overwrite_zip, &app_state)
        .await
        .expect("overwriting existing idle plugin should succeed");
    assert_eq!(summary.id, "replaceable-plugin");
    assert!(!target_dir.join("stale.txt").exists());
    assert!(target_dir.join("plugin.yaml").exists());
}

#[tokio::test]
async fn test_install_plugin_corrupt_archive_no_remnants() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let bad_zip = temp_dir.path().join("corrupt.zip");
    std::fs::write(&bad_zip, b"this is not a zip file").unwrap();

    let res = install_plugin_internal(&bad_zip, &app_state).await;
    assert!(matches!(res, Err(PluginError::ArchiveError(_))));
}

#[tokio::test]
async fn test_install_plugin_cannot_overwrite_running_job() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("busy.zip");
    create_valid_zip_archive(&zip_path, "busy-user-plugin");

    // Install first
    install_plugin_internal(&zip_path, &app_state)
        .await
        .unwrap();

    // Mark running job
    insert_running_job(&app_state, "job-123", "busy-user-plugin").await;

    // Attempt reinstall while running
    let res = install_plugin_internal(&zip_path, &app_state).await;
    assert!(
        matches!(res, Err(PluginError::ExecutionError(_))),
        "Expected ExecutionError when overwriting active running job, got {:?}",
        res
    );
}

#[tokio::test]
async fn test_install_plugin_ambiguous_multiple_manifests_rejected() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());
    let zip_path = temp_dir.path().join("ambiguous.zip");

    {
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);

        writer
            .start_file("plugin-a/plugin.yaml", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"manifest_version: 1\n").unwrap();

        writer
            .start_file("plugin-b/plugin.yaml", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"manifest_version: 1\n").unwrap();

        writer.finish().unwrap();
    }

    let err = install_plugin_internal(&zip_path, &app_state)
        .await
        .unwrap_err();
    match err {
        PluginError::ManifestInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected ManifestInvalid for plugin.yaml, got {:?}", other),
    }
}

#[tokio::test]
async fn test_install_plugin_state_save_failure_rolls_back_filesystem_and_registry() {
    let temp_dir = tempdir().unwrap();
    let app_state = create_test_app_state(temp_dir.path());

    // Make state_path a directory so rename(&temp_file_path, state_path) fails with EISDIR
    let state_path = temp_dir.path().join("plugin_state.yaml");
    std::fs::create_dir_all(&state_path).unwrap();

    let zip_path = temp_dir.path().join("rollback.zip");
    create_valid_zip_archive(&zip_path, "rollback-plugin");

    let res = install_plugin_internal(&zip_path, &app_state).await;
    assert!(
        res.is_err(),
        "Installation must fail when state saving fails"
    );

    // Verify rollback: target directory must NOT exist on disk
    let target_dir = temp_dir.path().join("rollback-plugin");
    assert!(
        !target_dir.exists(),
        "Target directory must be deleted/rolled back on state save failure"
    );

    // Verify rollback: in-memory registry must NOT contain the plugin
    let reg = app_state.plugins.read().await;
    assert!(
        !reg.plugins.contains_key("rollback-plugin"),
        "Registry must not retain plugin on state save failure"
    );
}
