//! Metadata manifest dan respons healthcheck.

use std::{fs, path::Path};

use serde_json::{json, Value};

pub fn load_manifest_metadata() -> (String, String) {
    let candidates = [
        std::env::current_dir()
            .ok()
            .map(|d| d.join("manifest.json")),
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("manifest.json"))),
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.json")),
    ];

    let meta = candidates
        .into_iter()
        .flatten()
        .find_map(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null);

    let pick = |key: &str, default: &str| {
        meta["metadata"][key]
            .as_str()
            .unwrap_or(default)
            .to_string()
    };
    (
        pick("id", "rgb-vegetation-detection"),
        pick("version", "1.0.0"),
    )
}

/// Healthcheck: semua dependensi ter-link saat compile, jadi selalu "available".
pub fn healthcheck_info() -> Value {
    let (plugin_id, version) = load_manifest_metadata();
    json!({
        "status": "healthy",
        "plugin_id": plugin_id,
        "version": version,
        "runtime": "rust",
        "dependencies": { "image": "available", "serde_json": "available" },
    })
}
