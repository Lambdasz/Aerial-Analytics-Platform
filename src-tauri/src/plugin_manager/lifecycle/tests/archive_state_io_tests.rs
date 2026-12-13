use std::io::{Cursor, Write};

use tempfile::tempdir;
use zip::write::SimpleFileOptions;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::lifecycle::archive_io::verify_and_extract_entry;
use crate::plugin_manager::lifecycle::state_io::{load_plugin_state, save_plugin_state};
use crate::plugin_manager::models::{PluginStateRecord, PluginStateStore};

#[test]
fn test_verify_and_extract_entry_safe() {
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        writer
            .start_file("valid/file.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"safe payload").unwrap();
        writer.finish().unwrap();
    }
    let dir = tempdir().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(buffer)).unwrap();
    let mut entry = archive.by_index(0).unwrap();
    let res = verify_and_extract_entry(&mut entry, dir.path());
    assert!(res.is_ok());
    assert_eq!(res.unwrap(), dir.path().join("valid/file.txt"));
}

#[test]
fn test_verify_and_extract_entry_zip_slip() {
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        writer
            .start_file("../evil.sh", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"evil payload").unwrap();
        writer.finish().unwrap();
    }
    let dir = tempdir().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(buffer)).unwrap();
    let mut entry = archive.by_index(0).unwrap();
    let res = verify_and_extract_entry(&mut entry, dir.path());
    assert!(res.is_err());
    match res.unwrap_err() {
        PluginError::SecurityViolation(msg) => {
            assert!(msg.contains("Zip-Slip") || msg.contains("escapes"));
        }
        other => panic!("Expected SecurityViolation, got {:?}", other),
    }
}

#[test]
fn test_load_plugin_state_nonexistent_returns_default() {
    let temp_dir = tempdir().unwrap();
    let missing_path = temp_dir.path().join("plugin_state.yaml");
    let store = load_plugin_state(&missing_path).expect("should return default on missing");
    assert_eq!(store.schema_version, 1);
    assert!(store.plugins.is_empty());
}

#[test]
fn test_save_plugin_state_atomic_and_load_roundtrip() {
    let temp_dir = tempdir().unwrap();
    let state_path = temp_dir.path().join("subdir").join("plugin_state.yaml");

    let mut store = PluginStateStore::default();
    store.plugins.insert(
        "rgb-exg".to_string(),
        PluginStateRecord {
            version: "1.0.0".to_string(),
            enabled: true,
            installed_at: "2026-09-15T14:32:00Z".to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({"threshold": 0.42}),
            stats: Default::default(),
        },
    );

    save_plugin_state(&state_path, &store).expect("save_plugin_state should succeed");
    assert!(
        state_path.exists(),
        "State file should exist after atomic save"
    );
    let raw = std::fs::read_to_string(&state_path).unwrap();
    assert!(
        !raw.trim_start().starts_with('{'),
        "Saved plugin state must be YAML, not JSON: {raw}"
    );

    let loaded = load_plugin_state(&state_path).expect("load_plugin_state should succeed");
    assert_eq!(loaded.schema_version, store.schema_version);
    assert!(loaded.plugins.contains_key("rgb-exg"));
    assert!(loaded.plugins.get("rgb-exg").unwrap().enabled);
    assert_eq!(
        loaded.plugins.get("rgb-exg").unwrap().custom_parameters["threshold"],
        0.42
    );
}

#[test]
fn test_load_plugin_state_ignores_legacy_json_and_roundtrips_yaml() {
    let temp_dir = tempdir().unwrap();
    let legacy_json_path = temp_dir.path().join("plugin_state.json");
    let yaml_path = temp_dir.path().join("plugin_state.yaml");

    std::fs::write(
        &legacy_json_path,
        r#"{
            "schema_version": 1,
            "updated_at": "2026-10-01T00:00:00Z",
            "plugins": {
                "legacy-plugin": {
                    "version": "1.0.0",
                    "source": "user",
                    "enabled": false,
                    "installed_at": "2026-10-01T00:00:00Z"
                }
            }
        }"#,
    )
    .unwrap();

    // Missing plugin_state.yaml must return default empty store even when plugin_state.json exists
    let empty_loaded = load_plugin_state(&yaml_path).expect("missing YAML returns default");
    assert!(empty_loaded.plugins.is_empty());

    let mut store = PluginStateStore::default();
    store.plugins.insert(
        "yaml-plugin".to_string(),
        PluginStateRecord {
            version: "2.1.0".to_string(),
            enabled: false,
            installed_at: "2026-11-01T12:00:00Z".to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({"mode": "ACCURATE"}),
            stats: Default::default(),
        },
    );

    save_plugin_state(&yaml_path, &store).expect("save YAML state");
    let raw = std::fs::read_to_string(&yaml_path).unwrap();
    assert!(!raw.trim_start().starts_with('{'));

    let roundtripped = load_plugin_state(&yaml_path).expect("load YAML state");
    let rec = roundtripped.plugins.get("yaml-plugin").unwrap();
    assert_eq!(rec.version, "2.1.0");
    assert!(!rec.enabled);
    assert_eq!(rec.custom_parameters["mode"], "ACCURATE");

    // Legacy plugin_state.yaml entries containing `source: builtin` / `source: user` still load cleanly.
    std::fs::write(
        &yaml_path,
        r#"schema_version: 1
updated_at: "2026-11-02T00:00:00Z"
plugins:
  legacy-builtin:
    version: "1.0.0"
    source: builtin
    enabled: false
    installed_at: "2026-10-01T00:00:00Z"
    last_healthcheck:
      status: healthy
      checked_at: "2026-10-01T01:00:00Z"
      message: null
    custom_parameters:
      threshold: 0.25
    stats:
      execution_count: 3
      last_executed_at: null
  legacy-user:
    version: "1.1.0"
    source: user
    enabled: true
    installed_at: "2026-10-02T00:00:00Z"
"#,
    )
    .unwrap();
    let legacy_loaded = load_plugin_state(&yaml_path).expect("legacy source YAML must load");
    let legacy_b = legacy_loaded.plugins.get("legacy-builtin").unwrap();
    assert!(!legacy_b.enabled);
    assert_eq!(legacy_b.custom_parameters["threshold"], 0.25);
    assert_eq!(legacy_b.stats.execution_count, 3);
    assert_eq!(
        legacy_b
            .last_healthcheck
            .as_ref()
            .map(|h| h.status.as_str()),
        Some("healthy")
    );
    assert!(legacy_loaded.plugins.get("legacy-user").unwrap().enabled);
}

#[test]
fn test_load_plugin_state_malformed_yaml_returns_state_error() {
    let temp_dir = tempdir().unwrap();
    let state_path = temp_dir.path().join("plugin_state.yaml");
    std::fs::write(&state_path, "schema_version: [broken").unwrap();

    let err = load_plugin_state(&state_path).unwrap_err();
    assert!(matches!(err, PluginError::StateError(_)));
}

#[test]
fn test_verify_and_extract_entry_rejects_symlinks() {
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        writer
            .add_symlink(
                "malicious_symlink",
                "/etc/passwd",
                SimpleFileOptions::default(),
            )
            .unwrap();
        writer.finish().unwrap();
    }
    let dir = tempdir().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(buffer)).unwrap();
    let mut entry = archive.by_index(0).unwrap();
    let res = verify_and_extract_entry(&mut entry, dir.path());
    assert!(res.is_err(), "Symlinks in zip must be rejected");
    assert!(matches!(
        res.unwrap_err(),
        PluginError::SecurityViolation(_)
    ));
}

#[test]
#[cfg(unix)]
fn test_verify_and_extract_entry_preserves_executable_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        let options = SimpleFileOptions::default().unix_permissions(0o755);
        writer.start_file("bin/run.sh", options).unwrap();
        writer.write_all(b"#!/bin/sh\necho ok\n").unwrap();
        writer.finish().unwrap();
    }
    let dir = tempdir().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(buffer)).unwrap();
    let mut entry = archive.by_index(0).unwrap();
    let extracted = verify_and_extract_entry(&mut entry, dir.path()).unwrap();
    let meta = std::fs::metadata(&extracted).unwrap();
    assert_eq!(
        meta.permissions().mode() & 0o111,
        0o111,
        "Executable bits must be preserved"
    );
}
