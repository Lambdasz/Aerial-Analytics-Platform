//! Keeps the shipped plugin manifests in line with `schemas/plugin.schema.yaml`
//! where the runtime validator is more lenient than the schema.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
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
    for entry in std::fs::read_dir(root.join("plugins")).expect("plugins dir") {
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
