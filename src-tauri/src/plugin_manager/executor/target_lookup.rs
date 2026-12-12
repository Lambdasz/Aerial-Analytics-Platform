//! # Domain 3 (Imperative Shell): Target Lookup & Metadata Autofill
//!
//! Synchronous SQLite metadata backfill and `plugin.yaml` target probing.

use std::path::{Path, PathBuf};

use super::types_and_gating::PluginExecutionTarget;
use crate::plugin_manager::error::PluginError;

/// Builds plugin payload metadata from the imported image row.
///
/// Returns `None` when the path is not a tracked library image or when the row
/// carries no usable values, so plugins keep their own fallbacks.
///
/// # Purity
/// Impure: performs a synchronous SQLite query against an already-open `&rusqlite::Connection`.
pub(super) fn autofill_image_metadata(
    conn: &rusqlite::Connection,
    image_path: &str,
) -> Option<serde_json::Value> {
    let image =
        crate::modules::module_01::flight_session::find_image_by_path(conn, image_path).ok()??;

    let mut metadata = serde_json::Map::new();
    if let (Some(width), Some(height)) = (image.width, image.height) {
        metadata.insert("resolution".to_string(), serde_json::json!([width, height]));
    }
    if let (Some(lat), Some(lon)) = (image.location_lat, image.location_lon) {
        metadata.insert(
            "gps".to_string(),
            serde_json::json!({ "lat": lat, "lon": lon }),
        );
    }
    // `altitude` is above sea level; only a real height above take-off is
    // sent as `relative_altitude`, which plugins treat as height above ground.
    if let Some(altitude) = image.gps_altitude_m {
        metadata.insert("altitude".to_string(), serde_json::json!(altitude));
    }
    if let Some(relative) = image.relative_altitude_m {
        metadata.insert("relative_altitude".to_string(), serde_json::json!(relative));
    }
    if let Some(focal) = image.focal_length_35mm {
        metadata.insert("focal_length_35mm".to_string(), serde_json::json!(focal));
    }
    if let Some(focal) = image.focal_length_mm {
        metadata.insert("focal_length_mm".to_string(), serde_json::json!(focal));
    }
    // Module 1's single GSD estimate; plugins use it before their own.
    if let Some(gsd_m) = image.gsd_m {
        metadata.insert("gsd_m".to_string(), serde_json::json!(gsd_m));
        if let Some(source) = &image.gsd_source {
            metadata.insert("gsd_source".to_string(), serde_json::json!(source));
        }
    }
    // Module 1's north-up footprint; plugins map pixels onto it instead of
    // rebuilding it from GPS and GSD.
    if let Some(bounds) = image.footprint_bounds {
        metadata.insert("bounds".to_string(), serde_json::json!(bounds));
    }
    if let Some(captured_at) = image.captured_at {
        metadata.insert(
            "timestamp".to_string(),
            serde_json::json!(captured_at.to_string()),
        );
    }

    if metadata.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(metadata))
    }
}

/// Attempts to read and parse `dir/plugin.yaml`, returning a [`PluginExecutionTarget`]
/// if `metadata.id` matches `plugin_id`.
///
/// # Purity
/// Impure filesystem I/O: checks `dir.is_dir()` and reads `plugin.yaml` from disk.
pub(super) fn try_load_target_from_dir(
    dir: &Path,
    plugin_id: &str,
) -> Option<PluginExecutionTarget> {
    if !dir.is_dir() {
        return None;
    }
    let manifest_path = dir.join("plugin.yaml");
    let content = std::fs::read_to_string(&manifest_path).ok()?;
    let val = serde_yaml::from_str::<serde_json::Value>(&content).ok()?;
    let id = val["metadata"]["id"].as_str().unwrap_or_default();
    if id != plugin_id {
        return None;
    }

    Some(PluginExecutionTarget {
        plugin_dir: dir.to_path_buf(),
        entrypoint: val["runtime"]["entrypoint"]
            .as_str()
            .unwrap_or("main.py")
            .to_string(),
        runtime_type: val["runtime"]["type"]
            .as_str()
            .unwrap_or("python")
            .to_string(),
        timeout_seconds: val["execution"]["timeout_seconds"].as_u64().unwrap_or(60),
    })
}

/// Locates a plugin's directory and manifest by `plugin_id`.
///
/// # Purity
/// Impure filesystem I/O: scans candidate plugin directories and reads `plugin.yaml`.
#[allow(dead_code)]
pub(super) fn find_plugin_info(plugin_id: &str) -> Result<PluginExecutionTarget, PluginError> {
    let possible_roots = [
        PathBuf::from("plugins"),
        PathBuf::from("../plugins"),
        PathBuf::from("../../plugins"),
    ];

    for root in &possible_roots {
        if !root.exists() {
            continue;
        }

        // Direct directory name check: plugins/<plugin_id>/plugin.yaml
        if let Some(target) = try_load_target_from_dir(&root.join(plugin_id), plugin_id) {
            return Ok(target);
        }

        // Search subdirectories for matching manifest ID
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.flatten() {
                if let Some(target) = try_load_target_from_dir(&entry.path(), plugin_id) {
                    return Ok(target);
                }
            }
        }
    }

    Err(PluginError::PluginUnavailable(plugin_id.to_string()))
}
