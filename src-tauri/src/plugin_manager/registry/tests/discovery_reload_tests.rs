use std::path::PathBuf;

use super::super::discovery_core::{build_discovery_output, DiscoveredPluginCandidate};
use super::super::discovery_io::{reload_plugins_internal, rescan_plugins_internal};
use super::super::index::PluginRegistry;
use super::fixtures::{test_app_state, valid_plugin_yaml};

fn valid_candidate(id: &str) -> DiscoveredPluginCandidate {
    DiscoveredPluginCandidate {
        plugin_dir: PathBuf::from("/mock/plugins").join(id),
        plugin_yaml_raw: valid_plugin_yaml(
            id,
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    }
}

#[test]
fn test_build_discovery_output_filters_invalid_and_sorts_deterministically() {
    let bad_yaml = DiscoveredPluginCandidate {
        plugin_dir: PathBuf::from("/mock/plugins/bad-yaml"),
        plugin_yaml_raw: "manifest_version: [not_closed".to_string(),
    };

    let missing_inputs = DiscoveredPluginCandidate {
        plugin_dir: PathBuf::from("/mock/plugins/missing-inputs"),
        plugin_yaml_raw: r#"manifest_version: 1
metadata:
  id: "missing-inputs"
  name: "Missing Inputs"
  version: "1.0.0"
  description: "Missing inputs"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
outputs:
  metrics: []
"#
        .to_string(),
    };

    let invalid_inputs = DiscoveredPluginCandidate {
        plugin_dir: PathBuf::from("/mock/plugins/invalid-inputs"),
        plugin_yaml_raw: r#"manifest_version: 1
metadata:
  id: "invalid-inputs"
  name: "Invalid Inputs"
  version: "1.0.0"
  description: "Empty MIME list"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
inputs:
  granularity: "single_image"
  supported_mime_types: []
outputs:
  metrics: []
"#
        .to_string(),
    };

    let order_a = vec![
        valid_candidate("zeta-plugin"),
        invalid_inputs.clone(),
        valid_candidate("alpha-plugin"),
        bad_yaml.clone(),
        valid_candidate("mid-plugin"),
        missing_inputs.clone(),
    ];

    let order_b = vec![
        missing_inputs,
        valid_candidate("mid-plugin"),
        bad_yaml,
        valid_candidate("alpha-plugin"),
        valid_candidate("zeta-plugin"),
        invalid_inputs,
    ];

    let out_a = build_discovery_output(order_a);
    let out_b = build_discovery_output(order_b);

    let ids_a: Vec<&str> = out_a
        .bundles
        .iter()
        .map(|b| b.manifest.metadata.id.as_str())
        .collect();
    let ids_b: Vec<&str> = out_b
        .bundles
        .iter()
        .map(|b| b.manifest.metadata.id.as_str())
        .collect();

    assert_eq!(ids_a, vec!["alpha-plugin", "mid-plugin", "zeta-plugin"]);
    assert_eq!(ids_a, ids_b);
    assert_eq!(out_a.warnings.len(), 3);
    assert_eq!(out_a.warnings, out_b.warnings);
    let mut sorted_warnings = out_a.warnings.clone();
    sorted_warnings.sort();
    assert_eq!(out_a.warnings, sorted_warnings);
}

#[test]
fn test_rescan_plugins_discovers_new_plugin_on_disk() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugins_root = temp_dir.path();

    // 1. Initially create plugin A
    let dir_a = plugins_root.join("plugin-a");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::write(
        dir_a.join("plugin.yaml"),
        valid_plugin_yaml(
            "plugin-a",
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();

    let state_path = plugins_root.join("plugin_state.yaml");
    let app_state = test_app_state(
        crate::init_plugin_registry_from_dir(plugins_root),
        Some(state_path),
        temp_dir.path().join("library"),
    );

    // Initially only plugin A
    let initial_reg = rescan_plugins_internal(&app_state);
    assert_eq!(initial_reg.plugins.len(), 1);
    assert!(initial_reg.plugins.contains_key("plugin-a"));

    // 2. Add plugin B to disk while app is running
    let dir_b = plugins_root.join("plugin-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::write(
        dir_b.join("plugin.yaml"),
        valid_plugin_yaml(
            "plugin-b",
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();

    // 3. Rescan discovers plugin B
    let rescanned = rescan_plugins_internal(&app_state);
    assert_eq!(rescanned.plugins.len(), 2);
    assert!(rescanned.plugins.contains_key("plugin-a"));
    assert!(rescanned.plugins.contains_key("plugin-b"));
}

#[tokio::test]
async fn test_reload_plugins_internal_updates_registry_and_returns_summaries() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugins_root = temp_dir.path();

    let dir_a = plugins_root.join("plugin-a");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::write(
        dir_a.join("plugin.yaml"),
        valid_plugin_yaml(
            "plugin-a",
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();

    let app_state = test_app_state(
        PluginRegistry::new(),
        Some(plugins_root.join("plugin_state.yaml")),
        temp_dir.path().join("library"),
    );

    let summaries = reload_plugins_internal(&app_state).await.unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].id, "plugin-a");

    let reg = app_state.plugins.read().await;
    assert!(reg.plugins.contains_key("plugin-a"));
}

#[test]
fn test_rescan_without_state_path_returns_empty_registry() {
    let temp_dir = tempfile::tempdir().unwrap();
    let app_state = test_app_state(PluginRegistry::new(), None, temp_dir.path().join("library"));

    let rescanned = rescan_plugins_internal(&app_state);
    assert!(rescanned.plugins.is_empty());
}
