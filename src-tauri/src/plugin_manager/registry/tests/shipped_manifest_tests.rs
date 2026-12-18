//! Keeps the published plugin manifests in line with `schemas/plugin.schema.yaml`
//! where the runtime validator is more lenient than the schema. The plugins
//! live in their own repositories; `src-tauri/tests/fixtures/plugin-manifests/`
//! holds copies of their `plugin.yaml`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn manifests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugin-manifests")
}

fn yaml(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_yaml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn shipped_layer_hints_use_schema_layer_types() {
    let root = repo_root();
    let schema = yaml(&root.join("schemas/plugin.schema.yaml"));
    let allowed: BTreeSet<String> = schema["properties"]["outputs"]["properties"]["artifacts"]
        ["items"]["properties"]["layer_hint"]["properties"]["layer_type"]["enum"]
        .as_array()
        .expect("layer_type enum in plugin.schema.yaml")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();

    let mut checked = 0;
    for entry in std::fs::read_dir(manifests_dir()).expect("plugin manifest fixtures") {
        let manifest_path = entry.expect("dir entry").path().join("plugin.yaml");
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = yaml(&manifest_path);
        for artifact in manifest["outputs"]["artifacts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(layer_type) = artifact["layer_hint"]["layer_type"].as_str() {
                assert!(
                    allowed.contains(layer_type),
                    "{}: artifact '{}' uses layer_type '{layer_type}', not in {allowed:?}",
                    manifest_path.display(),
                    artifact["key"].as_str().unwrap_or("?"),
                );
                checked += 1;
            }
        }
    }
    assert!(
        checked > 0,
        "no layer hints found; is the schema path still right?"
    );
}

#[test]
fn shipped_manifests_validate_and_vegetation_consumers_declare_module4() {
    use super::super::parse_and_validate_plugin_yaml;

    let mut validated = 0usize;
    let mut found_consumers = std::collections::BTreeSet::new();

    for entry in std::fs::read_dir(manifests_dir()).expect("plugin manifest fixtures") {
        let manifest_path = entry.expect("dir entry").path().join("plugin.yaml");
        if !manifest_path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("{}: {e}", manifest_path.display()));
        let contract = parse_and_validate_plugin_yaml(&raw)
            .unwrap_or_else(|e| panic!("{}: {e}", manifest_path.display()));
        validated += 1;

        let id = contract.manifest.metadata.id.as_str();
        if id == "vegetation-coverage-analytics" {
            found_consumers.insert(id.to_string());
            assert_eq!(
                contract.manifest.consumes.len(),
                1,
                "{id} must declare exactly 1 consumes rule"
            );
            let rule = &contract.manifest.consumes[0];
            assert_eq!(rule.from_plugin, "rgb-vegetation-detection");
            assert_eq!(rule.artifact, "vegetation_mask");
            assert_eq!(rule.path_param, "mask_path");
            assert_eq!(rule.format_prefix.as_deref(), Some("image/"));
            assert_eq!(
                rule.set_params.get("mask_source"),
                Some(&serde_json::json!("file"))
            );
        }
    }

    assert!(validated > 0, "expected shipped plugin manifests");
    assert_eq!(found_consumers.len(), 1);
}
