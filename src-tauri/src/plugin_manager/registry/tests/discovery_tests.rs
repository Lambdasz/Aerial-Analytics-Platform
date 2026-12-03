use std::path::Path;

use super::super::discovery_core::legacy_manifest_skip_warning;
use super::super::discovery_io::discover_plugins;
use super::fixtures::valid_plugin_yaml;

#[test]
fn test_discover_plugins_success_and_fault_tolerance() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugins_root = temp_dir.path();

    // 1. Valid plugin A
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

    // 2. Corrupt plugin B (invalid YAML)
    let dir_b = plugins_root.join("plugin-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::write(dir_b.join("plugin.yaml"), "manifest_version: [broken").unwrap();

    // 3. Plugin C (invalid inputs: empty supported_mime_types)
    let dir_c = plugins_root.join("plugin-c");
    std::fs::create_dir_all(&dir_c).unwrap();
    std::fs::write(
        dir_c.join("plugin.yaml"),
        r#"manifest_version: 1
metadata:
  id: "plugin-c"
  name: "Plugin C"
  version: "1.0.0"
  description: "C"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
inputs:
  granularity: "single_image"
  supported_mime_types: []
outputs:
  metrics: []
"#,
    )
    .unwrap();

    // 4. Valid plugin D
    let dir_d = plugins_root.join("plugin-d");
    std::fs::create_dir_all(&dir_d).unwrap();
    std::fs::write(
        dir_d.join("plugin.yaml"),
        valid_plugin_yaml(
            "plugin-d",
            "2.0.0",
            "binary",
            "detector",
            "batch",
            "image/tiff",
        ),
    )
    .unwrap();

    let discovered = discover_plugins(plugins_root).expect("discover_plugins should succeed");
    assert_eq!(
        discovered.len(),
        2,
        "Fault-tolerant discovery must skip corrupted plugins"
    );
    let ids: Vec<&str> = discovered
        .iter()
        .map(|b| b.manifest.metadata.id.as_str())
        .collect();
    assert_eq!(ids, vec!["plugin-a", "plugin-d"]);
}

#[test]
fn test_discover_plugins_loads_unified_plugin_yaml_and_skips_legacy_manifest_json() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugins_root = temp_dir.path();

    let yaml_dir = plugins_root.join("yaml-plugin");
    std::fs::create_dir_all(&yaml_dir).unwrap();
    std::fs::write(
        yaml_dir.join("plugin.yaml"),
        valid_plugin_yaml(
            "yaml-plugin",
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();

    let legacy_dir = plugins_root.join("legacy-plugin");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::write(
        legacy_dir.join("manifest.json"),
        r#"{
            "manifest_version": 1,
            "metadata": {"id": "legacy-plugin", "name": "Legacy", "version": "1.0.0", "description": "Legacy"},
            "runtime": {"type": "python", "entrypoint": "main.py"},
            "parameters": "parameters.json",
            "inputs": "inputs.json",
            "outputs": "outputs.json"
        }"#,
    )
    .unwrap();
    std::fs::write(legacy_dir.join("parameters.json"), r#"{"parameters": []}"#).unwrap();
    std::fs::write(
        legacy_dir.join("inputs.json"),
        r#"{"granularity": "single_image", "supported_mime_types": ["image/jpeg"]}"#,
    )
    .unwrap();
    std::fs::write(legacy_dir.join("outputs.json"), r#"{}"#).unwrap();

    let discovered = discover_plugins(plugins_root).expect("discover_plugins should succeed");
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].manifest.metadata.id, "yaml-plugin");

    // Non-file `plugin.yaml` (e.g. a directory) + `manifest.json` must also be skipped cleanly.
    let dir_named_yaml = plugins_root.join("dir-named-yaml");
    std::fs::create_dir_all(dir_named_yaml.join("plugin.yaml")).unwrap();
    std::fs::write(dir_named_yaml.join("manifest.json"), "{}").unwrap();
    let discovered_with_dir =
        discover_plugins(plugins_root).expect("discover_plugins should skip non-file plugin.yaml");
    assert_eq!(discovered_with_dir.len(), 1);
    assert_eq!(discovered_with_dir[0].manifest.metadata.id, "yaml-plugin");

    let warning = legacy_manifest_skip_warning(&legacy_dir);
    assert!(warning.contains("legacy-plugin"));
    assert!(warning.contains("manifest.json"));
    assert!(warning.contains("plugin.yaml"));
}

#[test]
fn test_discover_plugins_skips_corrupt_or_incomplete_plugin_yaml() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugins_root = temp_dir.path();

    let valid_dir = plugins_root.join("valid-plugin");
    std::fs::create_dir_all(&valid_dir).unwrap();
    std::fs::write(
        valid_dir.join("plugin.yaml"),
        valid_plugin_yaml(
            "valid-plugin",
            "1.0.0",
            "python",
            "main.py",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();

    let corrupt_dir = plugins_root.join("corrupt-yaml");
    std::fs::create_dir_all(&corrupt_dir).unwrap();
    std::fs::write(
        corrupt_dir.join("plugin.yaml"),
        "manifest_version: [not_closed",
    )
    .unwrap();

    let missing_inputs_dir = plugins_root.join("missing-inputs");
    std::fs::create_dir_all(&missing_inputs_dir).unwrap();
    std::fs::write(
        missing_inputs_dir.join("plugin.yaml"),
        r#"manifest_version: 1
metadata:
  id: "missing-inputs"
  name: "Missing Inputs"
  version: "1.0.0"
  description: "No inputs section"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
outputs:
  metrics: []
"#,
    )
    .unwrap();

    let discovered = discover_plugins(plugins_root).expect("discover_plugins should succeed");
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].manifest.metadata.id, "valid-plugin");
}

#[test]
fn test_discover_plugins_nonexistent_dir() {
    let fake_path = Path::new("/path/that/does/not/exist/definitely_not");
    let res = discover_plugins(fake_path);
    assert!(res.is_ok());
    assert_eq!(res.unwrap().len(), 0);
}

#[test]
fn test_legacy_manifest_skip_warning_mentions_plugin_dir_and_manifest_json() {
    let dir = Path::new("/plugins/legacy-example");
    let warning = legacy_manifest_skip_warning(dir);
    assert!(warning.contains("legacy-example"));
    assert!(warning.contains("manifest.json"));
    assert!(warning.contains("plugin.yaml"));
}
