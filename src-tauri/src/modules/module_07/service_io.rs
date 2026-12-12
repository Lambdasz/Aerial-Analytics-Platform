//! Imperative shell for Module 7 GUI operations: hardware/cache probe, SQLite run
//! listing, loading `plugin_output.json`, atomic review persistence, overlay re-rendering,
//! Module 3 spatial layer sync, and file exports.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use tauri::Emitter;

use crate::modules::module_03::sp_result::types::{
    FieldDef, LayerDisplayMode, LayerPayload, SpatialGeometry, SpatialProperties, SpatialResult,
};
use crate::modules::module_03::state::get_global_state;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::registry::check_plugin_health_internal;
use crate::plugin_manager::result_store::upsert_result;

use super::models::{
    GeoreferenceSnapshotDto, SaveTreeReviewRequest, SaveTreeReviewResult, SavedTreeReviewRecord,
    StoredTreeRunRow, TreeDetectionHardwareStatus, TreeDetectionRunDetail, TreeDetectionRunSummary,
    TreeExportFormat, TreeExportResult, TreePluginOutputDoc,
};
use super::review_core::{
    apply_gui_review, format_detections_csv, MANUAL_PREFIX, TREE_DETECTION_PLUGIN_ID,
};

const REVIEW_FILE_NAME: &str = "review_corrections.json";

fn io_err(msg: impl Into<String>) -> CommandError {
    CommandError {
        code: "IO_ERROR".to_string(),
        message: msg.into(),
    }
}

fn state_err(msg: impl Into<String>) -> CommandError {
    CommandError {
        code: "STATE_ERROR".to_string(),
        message: msg.into(),
    }
}

fn validation_err(msg: impl Into<String>) -> CommandError {
    CommandError {
        code: "VALIDATION_ERROR".to_string(),
        message: msg.into(),
    }
}

fn metric_f64(metrics: &Value, key: &str) -> f64 {
    metrics.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn metric_usize(metrics: &Value, key: &str) -> usize {
    metrics
        .get(key)
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64)))
        .unwrap_or(0) as usize
}

fn metric_str(metrics: &Value, key: &str, default: &str) -> String {
    metrics
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn metric_bool(metrics: &Value, key: &str) -> bool {
    metrics.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn artifact_path(artifacts: &Value, key: &str) -> Option<String> {
    artifacts
        .get(key)
        .and_then(|a| a.get("file_path"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn artifact_bounds(artifacts: &Value, key: &str) -> Option<[f64; 4]> {
    let arr = artifacts.get(key)?.get("bounds")?.as_array()?;
    if arr.len() != 4 {
        return None;
    }
    Some([
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ])
}

fn filename_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn review_file_beside(plugin_output_path: &Path) -> PathBuf {
    plugin_output_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(REVIEW_FILE_NAME)
}

fn georef_bounds(g: GeoreferenceSnapshotDto) -> [f64; 4] {
    let half_w_m = f64::from(g.width_px) * g.gsd_m / 2.0;
    let half_h_m = f64::from(g.height_px) * g.gsd_m / 2.0;
    let dlat = half_h_m / 111_320.0;
    let dlon = half_w_m / (111_320.0 * g.center.latitude.to_radians().cos().max(1e-6));
    [
        g.center.longitude - dlon,
        g.center.latitude - dlat,
        g.center.longitude + dlon,
        g.center.latitude + dlat,
    ]
}

fn derive_sibling_artifact_path(
    plugin_output_path: &Path,
    execution_id: &str,
    suffix: &str,
) -> PathBuf {
    let parent = plugin_output_path
        .parent()
        .unwrap_or_else(|| Path::new("."));
    if let Some(name) = plugin_output_path.file_name().and_then(|n| n.to_str()) {
        if let Some(prefix) = name.strip_suffix("_plugin_output.json") {
            return parent.join(format!("{prefix}_{suffix}"));
        }
    }
    parent.join(format!("{execution_id}_{suffix}"))
}

fn read_saved_review(plugin_output_path: &Path) -> Option<SavedTreeReviewRecord> {
    let path = review_file_beside(plugin_output_path);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            io_err(format!(
                "Cannot create directory '{}': {e}",
                parent.display()
            ))
        })?;
    }
    let tmp = target.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp, bytes)
        .map_err(|e| io_err(format!("Cannot write temp file '{}': {e}", tmp.display())))?;
    if let Err(err) = fs::rename(&tmp, target) {
        // On Windows, rename over an existing file may fail; copy+replace fallback cleanly.
        let _ = fs::remove_file(target);
        fs::rename(&tmp, target).map_err(|e2| {
            let _ = fs::remove_file(&tmp);
            io_err(format!(
                "Cannot replace '{}': {err} / {e2}",
                target.display()
            ))
        })?;
    }
    Ok(())
}

/// Probes real Module 7 CUDA/CPU hardware, Module 2 YAML GPU config, and persistent cache status.
pub async fn probe_tree_detection_status(
    state: &crate::AppState,
) -> Result<TreeDetectionHardwareStatus, CommandError> {
    let (plugin_version, plugin_enabled, gpu_support, gpu_driver) = {
        let registry = state.plugins.read().await;
        let Some(bundle) = registry.plugins.get(TREE_DETECTION_PLUGIN_ID) else {
            return Err(CommandError {
                code: "PLUGIN_NOT_FOUND".to_string(),
                message: format!(
                    "Plugin '{}' is not registered in Module 2",
                    TREE_DETECTION_PLUGIN_ID
                ),
            });
        };
        let gpu = bundle
            .manifest
            .execution
            .as_ref()
            .and_then(|e| e.gpu.as_ref());
        (
            bundle.manifest.metadata.version.clone(),
            bundle.enabled,
            gpu.map(|g| g.support.clone())
                .unwrap_or_else(|| "none".to_string()),
            gpu.and_then(|g| g.driver.clone()),
        )
    };

    let health = check_plugin_health_internal(TREE_DETECTION_PLUGIN_ID, state)
        .await
        .map_err(CommandError::from)?;

    let bridge = health
        .details
        .as_ref()
        .and_then(|d| d.get("python_bridge"))
        .cloned()
        .unwrap_or(Value::Null);
    let hardware = bridge.get("hardware").cloned().unwrap_or(Value::Null);
    let cache = bridge.get("model_cache").cloned().unwrap_or(Value::Null);

    let cuda_available = hardware
        .get("cuda_available")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let selected_device = bridge
        .get("selected_device")
        .and_then(Value::as_str)
        .unwrap_or(if cuda_available { "cuda" } else { "cpu" })
        .to_string();
    let device_name = hardware
        .get("device_name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "CPU".to_string());

    Ok(TreeDetectionHardwareStatus {
        plugin_id: TREE_DETECTION_PLUGIN_ID.to_string(),
        plugin_version,
        plugin_enabled,
        plugin_healthy: health.status == "healthy",
        selected_device,
        cuda_available,
        device_name,
        vram_mb: hardware.get("vram_mb").and_then(Value::as_u64),
        fp16_supported: hardware
            .get("fp16_supported")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        torch_version: hardware
            .get("torch_version")
            .and_then(Value::as_str)
            .map(str::to_string),
        gpu_policy_support: gpu_support,
        gpu_policy_driver: gpu_driver,
        fallback_reason: bridge
            .get("fallback_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
        model_cache_status: cache
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        model_cache_dir: cache
            .get("cache_dir")
            .and_then(Value::as_str)
            .map(str::to_string),
        model_cache_size_mb: cache.get("weights_size_mb").and_then(Value::as_f64),
        model_cache_sha256_prefix: cache
            .get("weights_sha256_prefix")
            .and_then(Value::as_str)
            .map(str::to_string),
        model_cache_error: cache
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string),
        error: health.error,
    })
}

fn row_to_summary(row: StoredTreeRunRow) -> TreeDetectionRunSummary {
    let plugin_output_path = artifact_path(&row.artifacts, "plugin_output");
    let tree_points_path = artifact_path(&row.artifacts, "tree_points");
    let overlay_path = artifact_path(&row.artifacts, "detection_overlay");
    let bounds = artifact_bounds(&row.artifacts, "detection_overlay");
    let has_review = metric_bool(&row.metrics, "reviewed_manually")
        || plugin_output_path
            .as_deref()
            .is_some_and(|p| review_file_beside(Path::new(p)).is_file());

    let preprocess = metric_f64(&row.metrics, "preprocess_time_ms");
    let model_load = metric_f64(&row.metrics, "model_load_time_ms");
    let inference = metric_f64(&row.metrics, "inference_time_ms");
    let postprocess = metric_f64(&row.metrics, "postprocess_time_ms");
    let total_sum = preprocess + model_load + inference + postprocess;

    TreeDetectionRunSummary {
        id: row.id,
        image_id: row.image_id,
        image_filename: filename_of(&row.image_path),
        image_path: row.image_path,
        session_id: row.session_id,
        session_name: row.session_name,
        execution_id: row.execution_id,
        tree_count: metric_usize(&row.metrics, "tree_count"),
        tree_density: metric_f64(&row.metrics, "tree_density"),
        tree_density_unit: metric_str(&row.metrics, "tree_density_unit", "per_ha"),
        analysis_area_m2: metric_f64(&row.metrics, "analysis_area_m2"),
        avg_confidence: metric_f64(&row.metrics, "avg_confidence"),
        confidence_threshold: metric_f64(&row.metrics, "confidence_threshold"),
        model_name: metric_str(&row.metrics, "model_name", "deepforest"),
        execution_status: metric_str(&row.metrics, "execution_status", "success"),
        execution_device: metric_str(&row.metrics, "execution_device", "cpu"),
        device_name: metric_str(&row.metrics, "device_name", "CPU"),
        mixed_precision: metric_bool(&row.metrics, "mixed_precision"),
        model_cache_hit: metric_bool(&row.metrics, "model_cache_hit"),
        total_time_ms: total_sum,
        preprocess_time_ms: preprocess,
        model_load_time_ms: model_load,
        inference_time_ms: inference,
        postprocess_time_ms: postprocess,
        created_at: row.created_at,
        has_review,
        plugin_output_path,
        tree_points_path,
        overlay_path,
        bounds,
    }
}

/// Lists stored Module 7 runs from SQLite, optionally filtered by `project_id`.
pub fn list_tree_detection_runs_db(
    conn: &Connection,
    project_id: Option<&str>,
) -> Result<Vec<TreeDetectionRunSummary>, CommandError> {
    let query = if project_id.is_some() {
        "SELECT r.id, r.image_id, COALESCE(i.file_path, ''), r.session_id, s.name,
                COALESCE(r.execution_id, r.id), r.metrics, r.artifacts, r.created_at
         FROM plugin_image_result r
         LEFT JOIN image i ON i.id = r.image_id
         LEFT JOIN session s ON s.id = COALESCE(r.session_id, i.session_id)
         WHERE r.plugin_id = ?1 AND s.project_id = ?2
         ORDER BY r.created_at DESC"
    } else {
        "SELECT r.id, r.image_id, COALESCE(i.file_path, ''), r.session_id, s.name,
                COALESCE(r.execution_id, r.id), r.metrics, r.artifacts, r.created_at
         FROM plugin_image_result r
         LEFT JOIN image i ON i.id = r.image_id
         LEFT JOIN session s ON s.id = COALESCE(r.session_id, i.session_id)
         WHERE r.plugin_id = ?1
         ORDER BY r.created_at DESC"
    };

    let mut stmt = conn
        .prepare(query)
        .map_err(|e| state_err(format!("Failed to query Module 7 runs: {e}")))?;

    let parse_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<StoredTreeRunRow> {
        let metrics_raw: String = row.get(6)?;
        let artifacts_raw: String = row.get(7)?;
        Ok(StoredTreeRunRow {
            id: row.get(0)?,
            image_id: row.get(1)?,
            image_path: row.get(2)?,
            session_id: row.get(3)?,
            session_name: row.get(4)?,
            execution_id: row.get(5)?,
            metrics: serde_json::from_str(&metrics_raw).unwrap_or_else(|_| json!({})),
            artifacts: serde_json::from_str(&artifacts_raw).unwrap_or_else(|_| json!({})),
            created_at: row.get(8)?,
        })
    };

    let rows: Vec<StoredTreeRunRow> = match project_id {
        Some(pid) => stmt
            .query_map(params![TREE_DETECTION_PLUGIN_ID, pid], parse_row)
            .map_err(|e| state_err(format!("Failed to read Module 7 runs: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| state_err(format!("Failed to decode Module 7 run row: {e}")))?,
        None => stmt
            .query_map(params![TREE_DETECTION_PLUGIN_ID], parse_row)
            .map_err(|e| state_err(format!("Failed to read Module 7 runs: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| state_err(format!("Failed to decode Module 7 run row: {e}")))?,
    };

    Ok(rows.into_iter().map(row_to_summary).collect())
}

fn encode_png_data_url(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(format!("data:image/png;base64,{}", BASE64.encode(bytes)))
}

/// Loads full detection list, statistics, timings, overlay preview, and saved review from disk.
#[allow(clippy::too_many_arguments)]
pub fn load_tree_detection_run_from_disk(
    plugin_output_path: &str,
    overlay_path: Option<&str>,
    tree_points_path: Option<&str>,
    bounds: Option<[f64; 4]>,
    image_id: Option<&str>,
    session_id: Option<&str>,
    execution_id: Option<&str>,
    execution_time_ms: Option<f64>,
) -> Result<TreeDetectionRunDetail, CommandError> {
    let out_path = Path::new(plugin_output_path);
    let raw = fs::read_to_string(out_path).map_err(|e| {
        io_err(format!(
            "Cannot read plugin_output.json '{}': {e}",
            out_path.display()
        ))
    })?;
    let doc: TreePluginOutputDoc = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| {
            io_err(format!(
                "Invalid plugin_output.json '{}': {e}",
                out_path.display()
            ))
        })?;

    let derived_overlay = overlay_path.map(PathBuf::from).or_else(|| {
        let p = derive_sibling_artifact_path(out_path, "", "detection_overlay.png");
        p.is_file().then_some(p)
    });
    let derived_points = tree_points_path.map(PathBuf::from).or_else(|| {
        let p = derive_sibling_artifact_path(out_path, "", "tree_points.geojson");
        p.is_file().then_some(p)
    });

    let overlay_data_url = derived_overlay.as_deref().and_then(encode_png_data_url);
    let review = read_saved_review(out_path);
    let total_time_ms = execution_time_ms
        .filter(|v| *v > 0.0)
        .or_else(|| {
            (doc.metadata.timings.total_time_ms > 0.0).then_some(doc.metadata.timings.total_time_ms)
        })
        .unwrap_or(doc.metadata.processing_time_s * 1000.0);

    let resolved_bounds = bounds.or_else(|| doc.metadata.georeference.map(georef_bounds));

    let image_path = doc
        .metadata
        .source_image_path
        .clone()
        .unwrap_or_else(|| doc.metadata.image_id.clone());
    let summary = TreeDetectionRunSummary {
        id: execution_id
            .unwrap_or(doc.metadata.image_id.as_str())
            .to_string(),
        image_id: image_id
            .unwrap_or(doc.metadata.image_id.as_str())
            .to_string(),
        image_filename: filename_of(&image_path),
        image_path,
        session_id: session_id.map(str::to_string),
        session_name: None,
        execution_id: execution_id.unwrap_or("run").to_string(),
        tree_count: doc.statistics.total_trees,
        tree_density: doc.statistics.density_value,
        tree_density_unit: doc.statistics.density_unit.clone(),
        analysis_area_m2: doc.statistics.area_m2,
        avg_confidence: doc.statistics.avg_confidence,
        confidence_threshold: doc.statistics.threshold_used,
        model_name: doc.metadata.model_name.clone(),
        execution_status: if doc.status == "partial" {
            "warning".to_string()
        } else {
            "success".to_string()
        },
        execution_device: doc.metadata.device.clone(),
        device_name: if doc.metadata.device_name.is_empty() {
            doc.metadata.device.clone()
        } else {
            doc.metadata.device_name.clone()
        },
        mixed_precision: doc.metadata.mixed_precision,
        model_cache_hit: doc.metadata.cache_hit,
        total_time_ms,
        preprocess_time_ms: doc.metadata.timings.preprocess_time_ms,
        model_load_time_ms: doc.metadata.timings.model_load_time_ms,
        inference_time_ms: doc.metadata.timings.inference_time_ms,
        postprocess_time_ms: doc.metadata.timings.postprocess_time_ms,
        created_at: doc.statistics.counted_at.clone(),
        has_review: review.is_some(),
        plugin_output_path: Some(plugin_output_path.to_string()),
        tree_points_path: derived_points.map(|p| p.to_string_lossy().into_owned()),
        overlay_path: derived_overlay.map(|p| p.to_string_lossy().into_owned()),
        bounds: resolved_bounds,
    };

    Ok(TreeDetectionRunDetail {
        summary,
        detections: doc.detections,
        statistics: doc.statistics,
        metadata: doc.metadata,
        bounds: resolved_bounds,
        overlay_data_url,
        review,
    })
}

fn find_tree_detection_binary(plugin_dir: &Path, entrypoint: &str) -> Option<PathBuf> {
    let direct = plugin_dir.join(entrypoint);
    if direct.is_file() {
        return Some(direct);
    }
    if cfg!(windows) && !entrypoint.ends_with(".exe") {
        let exe = plugin_dir.join(format!("{entrypoint}.exe"));
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

fn tree_point_fields() -> Vec<FieldDef> {
    [
        ("detection_id", "Tree ID", None, Some("text")),
        ("confidence", "Confidence", None, Some("number")),
        ("area_m2", "Crown Area", Some("m²"), Some("number")),
        ("source", "Source", None, Some("text")),
    ]
    .into_iter()
    .map(|(key, label, unit, kind)| FieldDef {
        key: key.to_string(),
        label: label.to_string(),
        unit: unit.map(str::to_string),
        visible: true,
        custom: false,
        kind: kind.map(str::to_string),
    })
    .collect()
}

fn sanitize_layer_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "tree_detection_reviewed".to_string()
    } else {
        cleaned
    }
}

/// Persists manual GUI corrections, regenerates artifacts & overlay, updates SQLite
/// (`plugin_image_result`), and syncs Module 3 Map Explorer layers.
pub fn save_tree_detection_review_impl(
    app: Option<&tauri::AppHandle>,
    state: &crate::AppState,
    plugin_binary: Option<PathBuf>,
    request: SaveTreeReviewRequest,
) -> Result<SaveTreeReviewResult, CommandError> {
    let out_path = PathBuf::from(&request.plugin_output_path);
    let raw = fs::read_to_string(&out_path)
        .map_err(|e| io_err(format!("Cannot read '{}': {e}", out_path.display())))?;
    let original: TreePluginOutputDoc = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| io_err(format!("Invalid plugin_output.json: {e}")))?;

    let now_utc = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let outcome = apply_gui_review(&original, &request, &now_utc).map_err(validation_err)?;

    let points_path = request
        .tree_points_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            derive_sibling_artifact_path(&out_path, &request.execution_id, "tree_points.geojson")
        });
    let overlay_path = request
        .overlay_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            derive_sibling_artifact_path(&out_path, &request.execution_id, "detection_overlay.png")
        });
    let resolved_bounds = request.bounds.or_else(|| {
        outcome
            .updated_output
            .metadata
            .georeference
            .map(georef_bounds)
    });

    let updated_doc_bytes = serde_json::to_vec_pretty(&outcome.updated_output)
        .map_err(|e| io_err(format!("Failed to serialize plugin_output.json: {e}")))?;
    atomic_write_bytes(&out_path, &updated_doc_bytes)?;

    let geojson_bytes = serde_json::to_vec_pretty(&outcome.updated_geojson)
        .map_err(|e| io_err(format!("Failed to serialize tree_points.geojson: {e}")))?;
    atomic_write_bytes(&points_path, &geojson_bytes)?;

    let review_bytes = serde_json::to_vec_pretty(&outcome.review_record)
        .map_err(|e| io_err(format!("Failed to serialize review_corrections.json: {e}")))?;
    atomic_write_bytes(&review_file_beside(&out_path), &review_bytes)?;

    // Re-render `detection_overlay.png` using Module 7's binary renderer (zero duplicated draw code).
    let overlay_updated = plugin_binary.is_some_and(|bin| {
        Command::new(bin)
            .arg("--render-overlay")
            .arg(&out_path)
            .arg(&overlay_path)
            .status()
            .is_ok_and(|s| s.success())
    });

    // Update SQLite `plugin_image_result` so Modules 10 & 11 see the verified numbers.
    let mut artifacts_map = Map::new();
    let mut overlay_entry = json!({
        "file_path": overlay_path.to_string_lossy(),
        "format": "image/png",
    });
    if let Some(bounds) = resolved_bounds {
        overlay_entry["bounds"] = json!(bounds);
    }
    artifacts_map.insert("detection_overlay".to_string(), overlay_entry);
    artifacts_map.insert(
        "tree_points".to_string(),
        json!({
            "file_path": points_path.to_string_lossy(),
            "format": "application/geo+json",
        }),
    );
    artifacts_map.insert(
        "plugin_output".to_string(),
        json!({
            "file_path": out_path.to_string_lossy(),
            "format": "application/json",
        }),
    );
    let artifacts_val = Value::Object(artifacts_map);

    {
        let conn = state
            .db
            .lock()
            .map_err(|_| state_err("Database lock poisoned while saving Module 7 review"))?;
        upsert_result(
            &conn,
            &request.image_id,
            request.session_id.as_deref(),
            TREE_DETECTION_PLUGIN_ID,
            Some(&request.execution_id),
            &outcome.updated_metrics,
            &artifacts_val,
        )
        .map_err(|e| state_err(format!("Failed to update plugin_image_result: {e}")))?;
    }

    // Synchronize Module 3 Map Explorer spatial layer when primary instance DB is initialized.
    let map_layer_synced = sync_reviewed_map_layers(
        app,
        state,
        &request,
        &outcome.updated_output,
        &outcome.updated_metrics,
        &overlay_path,
        overlay_updated,
        resolved_bounds,
    );

    let detail = load_tree_detection_run_from_disk(
        &request.plugin_output_path,
        Some(&overlay_path.to_string_lossy()),
        Some(&points_path.to_string_lossy()),
        resolved_bounds,
        Some(&request.image_id),
        request.session_id.as_deref(),
        Some(&request.execution_id),
        None,
    )?;

    Ok(SaveTreeReviewResult {
        detail,
        removed_count: outcome.removed_count,
        edited_count: outcome.edited_count,
        added_count: outcome.added_count,
        overlay_updated,
        map_layer_synced,
    })
}

#[allow(clippy::too_many_arguments)]
fn sync_reviewed_map_layers(
    app: Option<&tauri::AppHandle>,
    state: &crate::AppState,
    request: &SaveTreeReviewRequest,
    doc: &TreePluginOutputDoc,
    metrics: &Value,
    overlay_path: &Path,
    overlay_updated: bool,
    resolved_bounds: Option<[f64; 4]>,
) -> bool {
    let mut synced_any = false;
    let mut extra = Map::new();
    extra.insert("metrics".to_string(), metrics.clone());
    extra.insert(
        "plugin_execution_id".to_string(),
        Value::String(request.execution_id.clone()),
    );
    extra.insert("reviewed_manually".to_string(), Value::Bool(true));

    {
        let spatial_results: Vec<SpatialResult> = doc
            .detections
            .iter()
            .map(|tree| {
                let is_manual = tree.detection_id.starts_with(MANUAL_PREFIX);
                let mut props = Map::new();
                props.insert("detection_id".into(), json!(tree.detection_id));
                props.insert("confidence".into(), json!(tree.confidence));
                props.insert("area_m2".into(), json!(tree.area_m2));
                props.insert(
                    "source".into(),
                    json!(if is_manual { "manual_review" } else { "model" }),
                );
                props.insert(
                    "marker-color".into(),
                    json!(if is_manual { "#0066cc" } else { "#1a7f37" }),
                );
                SpatialResult {
                    source: request.execution_id.clone(),
                    geometry: SpatialGeometry::Point {
                        coordinates: vec![tree.center.longitude, tree.center.latitude],
                    },
                    properties: SpatialProperties::Generic(props),
                    image_url: None,
                    edited_fields: is_manual.then(|| vec!["manual_addition".to_string()]),
                    extra: Map::new(),
                }
            })
            .collect();

        let layer_id = sanitize_layer_id(&format!("{}_tree_points", request.execution_id));
        let payload = LayerPayload {
            layer_id,
            layer_name: format!("Tree Detection ({}) · tree_points", doc.metadata.image_id),
            display_preference: LayerDisplayMode::Point {
                color: "#1a7f37".to_string(),
                icon: "tree_marker".to_string(),
                image_url: None,
                fields: Some(tree_point_fields()),
            },
            spatial_results,
            updated_at: Some(Utc::now().to_rfc3339()),
            concurrency_token: None,
            extra: extra.clone(),
        };

        let saved = crate::modules::module_03::db_io::with_db_connection(state, |conn| {
            crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(conn, &payload)
                .map(|()| payload)
        });
        if let Ok(saved_payload) = saved {
            if let Some(handle) = app {
                let _ = handle.emit("spatial_result:saved", &saved_payload);
            }
            synced_any = true;
        }
    }

    if overlay_updated && overlay_path.is_file() {
        if let Some([min_lon, min_lat, max_lon, max_lat]) = resolved_bounds {
            let layer_id =
                sanitize_layer_id(&format!("{}_detection_overlay", request.execution_id));
            let overlays_dir = get_global_state().storage_dir.join("overlays");
            if fs::create_dir_all(&overlays_dir).is_ok() {
                let dest = overlays_dir.join(format!("{layer_id}.png"));
                if fs::copy(overlay_path, &dest).is_ok() {
                    let payload = LayerPayload {
                        layer_id: layer_id.clone(),
                        layer_name: format!(
                            "Tree Detection ({}) · detection_overlay",
                            doc.metadata.image_id
                        ),
                        display_preference: LayerDisplayMode::ImageOverlay {
                            image_url: format!("map_storage/overlays/{layer_id}.png"),
                            opacity: 0.75,
                            bounds: [[min_lat, min_lon], [max_lat, max_lon]],
                            fields: None,
                        },
                        spatial_results: vec![SpatialResult {
                            source: request.execution_id.clone(),
                            geometry: SpatialGeometry::Point {
                                coordinates: vec![
                                    (min_lon + max_lon) / 2.0,
                                    (min_lat + max_lat) / 2.0,
                                ],
                            },
                            properties: SpatialProperties::Generic(Map::new()),
                            image_url: None,
                            edited_fields: None,
                            extra: Map::new(),
                        }],
                        updated_at: Some(Utc::now().to_rfc3339()),
                        concurrency_token: None,
                        extra,
                    };
                    let saved =
                        crate::modules::module_03::db_io::with_db_connection(state, |conn| {
                            crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(
                                conn, &payload,
                            )
                            .map(|()| payload)
                        });
                    if let Ok(saved_payload) = saved {
                        if let Some(handle) = app {
                            let _ = handle.emit("spatial_result:saved", &saved_payload);
                        }
                        synced_any = true;
                    }
                }
            }
        }
    }

    synced_any
}

/// Resolves the Module 7 binary path from the registered plugin bundle.
pub async fn resolve_tree_detection_binary(state: &crate::AppState) -> Option<PathBuf> {
    let registry = state.plugins.read().await;
    let bundle = registry.plugins.get(TREE_DETECTION_PLUGIN_ID)?;
    find_tree_detection_binary(&bundle.install_path, &bundle.manifest.runtime.entrypoint)
}

/// Exports the current or reviewed Module 7 results as GeoJSON, JSON, or CSV.
pub fn export_tree_detection_results_impl(
    plugin_output_path: &str,
    format: TreeExportFormat,
    destination_path: Option<&str>,
    default_dir: Option<&Path>,
    preview_only: bool,
) -> Result<TreeExportResult, CommandError> {
    let out_path = Path::new(plugin_output_path);
    let raw = fs::read_to_string(out_path)
        .map_err(|e| io_err(format!("Cannot read '{}': {e}", out_path.display())))?;
    let doc: TreePluginOutputDoc = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| io_err(format!("Invalid plugin_output.json: {e}")))?;

    let (ext, content) = match format {
        TreeExportFormat::GeoJson => {
            let parsed: Value = serde_json::from_str(&doc.geojson)
                .unwrap_or_else(|_| super::review_core::build_tree_points_geojson(&doc.detections));
            let pretty = serde_json::to_string_pretty(&parsed)
                .map_err(|e| io_err(format!("Failed to format GeoJSON: {e}")))?;
            ("geojson", pretty)
        }
        TreeExportFormat::Json => {
            let pretty = serde_json::to_string_pretty(&doc)
                .map_err(|e| io_err(format!("Failed to format JSON: {e}")))?;
            ("json", pretty)
        }
        TreeExportFormat::Csv => ("csv", format_detections_csv(&doc)),
    };

    if preview_only {
        return Ok(TreeExportResult {
            file_path: None,
            format,
            record_count: doc.detections.len(),
            preview_text: Some(content),
        });
    }

    let target = match destination_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => PathBuf::from(custom),
        None => {
            let base_dir = default_dir
                .map(Path::to_path_buf)
                .unwrap_or_else(|| get_global_state().storage_dir.join("exports"));
            let stamp = Utc::now().format("%Y%m%d_%H%M%S");
            let safe_img: String = doc
                .metadata
                .image_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            base_dir.join(format!("tree_detection_{safe_img}_{stamp}.{ext}"))
        }
    };

    atomic_write_bytes(&target, content.as_bytes())?;
    Ok(TreeExportResult {
        file_path: Some(target.to_string_lossy().into_owned()),
        format,
        record_count: doc.detections.len(),
        preview_text: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_07::models::{
        ExecutionTimingsDto, GeoreferenceSnapshotDto, ManualTreeAddition, TreeBBox,
        TreeDetectionItem, TreeDetectionMetadataDto, TreeDetectionStatisticsDto, TreeEditPatch,
        TreeGeoCoordinate,
    };
    use crate::plugin_manager::executor::ActiveJobTracker;
    use crate::plugin_manager::registry::PluginRegistry;
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;
    use tokio::sync::RwLock;

    fn make_test_state(dir: &Path) -> crate::AppState {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory sqlite");
        crate::modules::module_01::init_schema(&conn).expect("m01 schema");
        crate::plugin_manager::result_store::migrate_result_schema(&conn).expect("result schema");
        conn.execute(
            "INSERT INTO project (id, name, created_at, updated_at) VALUES ('p1', 'Forest Site', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("insert project");
        conn.execute(
            "INSERT INTO session (id, project_id, name, status, created_at, updated_at) VALUES ('s1', 'p1', 'Flight 1', 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("insert session");
        conn.execute(
            "INSERT INTO image (id, session_id, file_path, file_size, format) VALUES ('img1', 's1', 'sample_forest.jpg', 1024, 'jpeg')",
            [],
        )
        .expect("insert image");

        crate::AppState {
            plugins: Arc::new(RwLock::new(PluginRegistry::default())),
            jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
            state_path: None,
            db: Arc::new(Mutex::new(conn)),
            library_root: Arc::new(dir.to_path_buf()),
        }
    }

    fn write_sample_run(dir: &Path) -> (PathBuf, PathBuf) {
        let out_path = dir.join("exec_test_plugin_output.json");
        let points_path = dir.join("exec_test_tree_points.geojson");
        let doc = TreePluginOutputDoc {
            status: "success".to_string(),
            detections: vec![
                TreeDetectionItem {
                    detection_id: "img1-deepforest-0001".to_string(),
                    bbox: TreeBBox {
                        x_min: 10.0,
                        y_min: 10.0,
                        x_max: 50.0,
                        y_max: 50.0,
                    },
                    center: TreeGeoCoordinate {
                        latitude: -1.2445,
                        longitude: 116.8535,
                    },
                    confidence: 0.85,
                    area_m2: 16.0,
                },
                TreeDetectionItem {
                    detection_id: "img1-deepforest-0002".to_string(),
                    bbox: TreeBBox {
                        x_min: 80.0,
                        y_min: 80.0,
                        x_max: 120.0,
                        y_max: 120.0,
                    },
                    center: TreeGeoCoordinate {
                        latitude: -1.2446,
                        longitude: 116.8536,
                    },
                    confidence: 0.75,
                    area_m2: 14.0,
                },
            ],
            statistics: TreeDetectionStatisticsDto {
                total_trees: 2,
                avg_confidence: 0.80,
                counted_at: "2026-01-01T00:00:00Z".to_string(),
                density_value: 12.5,
                density_unit: "per_ha".to_string(),
                area_m2: 1600.0,
                removed_low_confidence: 1,
                threshold_used: 0.2,
                plot_id: None,
                trees_outside_area: 0,
            },
            geojson: r#"{"type":"FeatureCollection","features":[]}"#.to_string(),
            metadata: TreeDetectionMetadataDto {
                plugin_version: "1.1.0".to_string(),
                model_name: "deepforest".to_string(),
                model_version: Some("weecology/deepforest-tree".to_string()),
                executed_at: "2026-01-01T00:00:00Z".to_string(),
                device: "cuda".to_string(),
                device_name: "NVIDIA GeForce RTX 2050".to_string(),
                cuda_available: true,
                mixed_precision: true,
                cache_hit: true,
                cache_dir: Some("/tmp/model_cache".to_string()),
                fallback_reason: None,
                image_id: "img1".to_string(),
                project_id: "p1".to_string(),
                processing_time_s: 1.047,
                timings: ExecutionTimingsDto {
                    preprocess_time_ms: 25.0,
                    model_load_time_ms: 800.0,
                    inference_time_ms: 210.0,
                    postprocess_time_ms: 12.0,
                    total_time_ms: 1047.0,
                },
                georeference: Some(GeoreferenceSnapshotDto {
                    center: TreeGeoCoordinate {
                        latitude: -1.2445,
                        longitude: 116.8535,
                    },
                    gsd_m: 0.1,
                    width_px: 400,
                    height_px: 400,
                    rotation_deg: 0.0,
                }),
                source_image_path: Some("sample_forest.jpg".to_string()),
                warnings: Vec::new(),
            },
        };
        fs::write(&out_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        fs::write(&points_path, doc.geojson.as_bytes()).unwrap();
        (out_path, points_path)
    }

    #[test]
    fn end_to_end_load_save_review_db_sync_and_export() {
        let tmp = TempDir::new().expect("tempdir");
        let state = make_test_state(tmp.path());
        let (out_path, points_path) = write_sample_run(tmp.path());

        // Seed initial SQLite plugin_image_result row
        {
            let conn = state.db.lock().unwrap();
            let metrics = json!({
                "tree_count": 2,
                "tree_density": 12.5,
                "tree_density_unit": "per_ha",
                "analysis_area_m2": 1600.0,
                "avg_confidence": 0.80,
                "execution_device": "cuda",
                "device_name": "NVIDIA GeForce RTX 2050",
                "mixed_precision": true,
                "model_cache_hit": true,
                "preprocess_time_ms": 25.0,
                "model_load_time_ms": 800.0,
                "inference_time_ms": 210.0,
                "postprocess_time_ms": 12.0
            });
            let artifacts = json!({
                "plugin_output": { "file_path": out_path.to_string_lossy(), "format": "application/json" },
                "tree_points": { "file_path": points_path.to_string_lossy(), "format": "application/geo+json" }
            });
            upsert_result(
                &conn,
                "img1",
                Some("s1"),
                TREE_DETECTION_PLUGIN_ID,
                Some("exec_test"),
                &metrics,
                &artifacts,
            )
            .expect("seed result");

            let runs = list_tree_detection_runs_db(&conn, Some("p1")).expect("list runs");
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].tree_count, 2);
            assert_eq!(runs[0].execution_device, "cuda");
            assert!(runs[0].model_cache_hit);
        }

        // Load run detail from disk
        let loaded = load_tree_detection_run_from_disk(
            &out_path.to_string_lossy(),
            None,
            Some(&points_path.to_string_lossy()),
            None,
            Some("img1"),
            Some("s1"),
            Some("exec_test"),
            Some(1047.0),
        )
        .expect("load run");
        assert_eq!(loaded.detections.len(), 2);
        assert_eq!(loaded.statistics.density_value, 12.5);

        // Save manual review: remove 1 false positive, edit 1 confidence, add 2 missed trees
        let saved = save_tree_detection_review_impl(
            None,
            &state,
            None,
            SaveTreeReviewRequest {
                execution_id: "exec_test".to_string(),
                image_id: "img1".to_string(),
                session_id: Some("s1".to_string()),
                plugin_output_path: out_path.to_string_lossy().into_owned(),
                overlay_path: None,
                tree_points_path: Some(points_path.to_string_lossy().into_owned()),
                bounds: None,
                reviewer_id: "qa-analyst".to_string(),
                note: Some("Verified canopy crowns".to_string()),
                remove_detection_ids: vec!["img1-deepforest-0002".to_string()],
                edited_detections: vec![TreeEditPatch {
                    detection_id: "img1-deepforest-0001".to_string(),
                    confidence: 0.92,
                    latitude: -1.2445,
                    longitude: 116.8535,
                    area_m2: 18.5,
                }],
                manual_additions: vec![
                    ManualTreeAddition {
                        detection_id: None,
                        latitude: -1.2444,
                        longitude: 116.8534,
                        confidence: 1.0,
                        area_m2: Some(15.0),
                    },
                    ManualTreeAddition {
                        detection_id: None,
                        latitude: -1.2447,
                        longitude: 116.8537,
                        confidence: 0.95,
                        area_m2: None,
                    },
                ],
                density_unit: Some("per_ha".to_string()),
            },
        )
        .expect("save review");

        assert_eq!(saved.removed_count, 1);
        assert_eq!(saved.edited_count, 1);
        assert_eq!(saved.added_count, 2);
        assert_eq!(saved.detail.detections.len(), 3);
        // 3 trees / 1600 m^2 * 10_000 = 18.75 trees/ha
        assert!((saved.detail.statistics.density_value - 18.75).abs() < 1e-6);

        // Verify SQLite `plugin_image_result` reflects updated count & density
        {
            let conn = state.db.lock().unwrap();
            let runs = list_tree_detection_runs_db(&conn, Some("p1")).expect("re-list");
            assert_eq!(runs[0].tree_count, 3);
            assert!((runs[0].tree_density - 18.75).abs() < 1e-6);
            assert!(runs[0].has_review);
        }

        // Verify exports (GeoJSON, JSON, CSV) match reviewed records
        let geojson_dest = tmp.path().join("export.geojson");
        let csv_dest = tmp.path().join("export.csv");
        let json_dest = tmp.path().join("export.json");

        let g = export_tree_detection_results_impl(
            &out_path.to_string_lossy(),
            TreeExportFormat::GeoJson,
            Some(&geojson_dest.to_string_lossy()),
            None,
            false,
        )
        .expect("export geojson");
        assert_eq!(g.record_count, 3);
        assert!(geojson_dest.is_file());

        let c = export_tree_detection_results_impl(
            &out_path.to_string_lossy(),
            TreeExportFormat::Csv,
            Some(&csv_dest.to_string_lossy()),
            None,
            false,
        )
        .expect("export csv");
        assert_eq!(c.record_count, 3);
        let csv_text = fs::read_to_string(&csv_dest).unwrap();
        assert!(csv_text.contains("manual-0001"));
        assert!(csv_text.contains("18.75"));

        let j = export_tree_detection_results_impl(
            &out_path.to_string_lossy(),
            TreeExportFormat::Json,
            Some(&json_dest.to_string_lossy()),
            None,
            false,
        )
        .expect("export json");
        assert_eq!(j.record_count, 3);
        assert!(json_dest.is_file());

        // Removing every remaining tree yields 0 detections, 0 density, and 0 avg confidence
        let remove_all_ids: Vec<String> = saved
            .detail
            .detections
            .iter()
            .map(|d| d.detection_id.clone())
            .collect();
        let cleared = save_tree_detection_review_impl(
            None,
            &state,
            None,
            SaveTreeReviewRequest {
                execution_id: "exec_test".to_string(),
                image_id: "img1".to_string(),
                session_id: Some("s1".to_string()),
                plugin_output_path: out_path.to_string_lossy().into_owned(),
                overlay_path: None,
                tree_points_path: Some(points_path.to_string_lossy().into_owned()),
                bounds: None,
                reviewer_id: "qa-analyst".to_string(),
                note: Some("Cleared false positives".to_string()),
                remove_detection_ids: remove_all_ids,
                edited_detections: vec![],
                manual_additions: vec![],
                density_unit: Some("per_ha".to_string()),
            },
        )
        .expect("clear all detections");
        assert_eq!(cleared.detail.detections.len(), 0);
        assert_eq!(cleared.detail.statistics.total_trees, 0);
        assert_eq!(cleared.detail.statistics.density_value, 0.0);
        assert_eq!(cleared.detail.statistics.avg_confidence, 0.0);
    }
}
