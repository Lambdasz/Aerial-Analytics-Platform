//! Publishes a completed plugin run into Module 3 map storage.
//!
//! Thin command: it validates the incoming result, converts the first GeoJSON
//! artifact into a `LayerPayload`, and hands it to the shared map state, which
//! persists it and broadcasts `spatial_result:saved` so Map Explorer refreshes
//! itself. Raster-only results (mask/overlay PNGs carrying WGS84 bounds) are
//! copied into `map_storage/overlays/` and published as image-overlay layers.

use crate::models::photo_frame::PhotoFrame;
use crate::modules::module_03::orm_schema::{aoi, session};
use crate::modules::module_03::photos::photo_query_logic::normalize_optional_id;
use crate::modules::module_03::sp_result::photo_frame_logic;
use crate::modules::module_03::sp_result::types::{
    FieldDef, LayerDisplayMode, LayerPayload, SpatialGeometry, SpatialProperties, SpatialResult,
};
use crate::modules::module_03::state::get_global_state;
use crate::plugin_manager::error::CommandError;
use diesel::prelude::*;
use serde_json::{Map, Value};
use tauri::Emitter;

/// Coverage layer styling: green fill, translucent so the basemap shows through.
const LAYER_COLOR: &str = "#1a7f37";
const LAYER_OPACITY: f64 = 0.5;

/// Sanitizes a plugin execution id into a valid spatial-result layer id.
fn layer_id_from(execution_id: &str) -> String {
    let sanitized: String = execution_id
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
    if sanitized.is_empty() {
        "plugin_result".to_string()
    } else {
        sanitized
    }
}

/// Finds the first GeoJSON artifact advertised by a plugin result.
#[cfg(test)]
fn geojson_artifact_path(result: &Value) -> Option<String> {
    result["artifacts"]
        .as_object()?
        .values()
        .find(|artifact| {
            artifact["format"]
                .as_str()
                .is_some_and(|format| format == "application/geo+json")
                || artifact["file_path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with(".geojson"))
        })
        .and_then(|artifact| artifact["file_path"].as_str())
        .map(str::to_string)
}

/// Finds a raster artifact that carries WGS84 bounds, preferring the human
/// friendly overlay over the raw mask. Returns `(file_path, bounds)` where
/// bounds are `[min_lon, min_lat, max_lon, max_lat]`.
#[cfg(test)]
fn raster_artifact(result: &Value) -> Option<(String, [f64; 4])> {
    let artifacts = result["artifacts"].as_object()?;
    let preferred = [
        "detection_overlay",
        "overlay",
        "vegetation_mask",
        "mask_image",
    ];
    let mut ordered: Vec<&Value> = preferred
        .iter()
        .filter_map(|key| artifacts.get(*key))
        .collect();
    ordered.extend(artifacts.values());

    ordered.into_iter().find_map(|artifact| {
        let format = artifact["format"].as_str().unwrap_or("");
        if !format.starts_with("image/") {
            return None;
        }
        let path = artifact["file_path"].as_str()?.to_string();
        let bounds: Vec<f64> = artifact["bounds"]
            .as_array()?
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        if bounds.len() != 4 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
            return None;
        }
        Some((path, [bounds[0], bounds[1], bounds[2], bounds[3]]))
    })
}

/// Bounds of one raster artifact as `[min_lon, min_lat, max_lon, max_lat]`.
fn raster_artifact_for(artifact: &Value) -> Option<(String, [f64; 4])> {
    let format = artifact["format"].as_str().unwrap_or("");
    if !format.starts_with("image/") {
        return None;
    }
    let path = artifact["file_path"].as_str()?.to_string();
    let bounds: Vec<f64> = artifact["bounds"]
        .as_array()?
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    if bounds.len() != 4 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return None;
    }
    Some((path, [bounds[0], bounds[1], bounds[2], bounds[3]]))
}

/// Finds a raster artifact that carries WGS84 bounds, preferring the human
/// friendly overlay over the raw mask. Returns `(file_path, bounds)` where
/// bounds are `[min_lon, min_lat, max_lon, max_lat]`.
/// Converts one GeoJSON feature into a spatial result. Pure.
fn convert_feature(feature: &Value, source: &str) -> Result<Option<SpatialResult>, CommandError> {
    let geometry: SpatialGeometry = match serde_json::from_value(feature["geometry"].clone()) {
        Ok(geometry) => geometry,
        Err(_) => return Ok(None),
    };
    let properties: Map<String, Value> = feature["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    Ok(Some(SpatialResult {
        source: source.to_string(),
        geometry,
        properties: SpatialProperties::Generic(properties),
        image_url: None,
        edited_fields: None,
        extra: Map::new(),
    }))
}

/// Attributes shown in the popup for coverage cells.
fn coverage_fields() -> Vec<FieldDef> {
    [
        ("cell_id", "Cell", Some("text")),
        ("coverage_percentage", "Coverage", Some("number")),
        ("classification", "Class", Some("text")),
        ("vegetation_pixels", "Vegetation pixels", Some("number")),
        ("total_pixels", "Total pixels", Some("number")),
    ]
    .into_iter()
    .map(|(key, label, kind)| FieldDef {
        key: key.to_string(),
        label: label.to_string(),
        unit: None,
        visible: true,
        custom: false,
        kind: kind.map(str::to_string),
    })
    .collect()
}

/// Selects coverage-specific popup fields only when the features actually carry
/// coverage attributes; otherwise returns `None` so Module 3's frontend renders
/// all plugin-specific properties dynamically (e.g. Module 6/7/8 outputs). Pure.
fn select_vector_fields(spatial_results: &[SpatialResult]) -> Option<Vec<FieldDef>> {
    let has_coverage_keys = spatial_results.iter().any(|item| match &item.properties {
        SpatialProperties::Generic(map) => {
            map.contains_key("coverage_percentage") || map.contains_key("cell_id")
        }
        _ => false,
    });
    has_coverage_keys.then(coverage_fields)
}

/// Builds the `extra` metadata map stored alongside a published spatial layer. Pure.
fn build_layer_extra(
    execution_id: &str,
    result: &Value,
    aoi_id: Option<&str>,
    aoi_name: Option<&str>,
) -> Map<String, Value> {
    let mut extra = Map::new();
    extra.insert("metrics".to_string(), result["metrics"].clone());
    extra.insert(
        "plugin_execution_id".to_string(),
        Value::String(execution_id.to_string()),
    );
    if let Some(id) = aoi_id.filter(|s| !s.trim().is_empty()) {
        extra.insert("aoi_id".to_string(), Value::String(id.to_string()));
    }
    if let Some(name) = aoi_name.filter(|s| !s.trim().is_empty()) {
        extra.insert("aoi_name".to_string(), Value::String(name.to_string()));
    }
    extra
}

/// Publish a finished plugin run so Map Explorer shows its output.
///
/// Every artifact becomes its own layer: GeoJSON artifacts become polygon or
/// point layers, georeferenced rasters become image-overlay layers under
/// `map_storage/overlays/`. Binary masks and vector zonations from the same run
/// therefore stay independently toggleable instead of one hiding the rest.
///
/// When `aoi_id` is provided, the run is scoped to a specific AOI polygon:
/// layers are tagged with `aoi_id`/`aoi_name` in `extra` and full-image metrics
/// in `plugin_image_result` (read by Modules 10 and 11) are left untouched.
///
/// `photo_frame` is given for runs on a flight photo turned by its camera
/// heading: plugins work on the photo's unrotated north-up box, so their
/// vector output is turned about the photo centre and raster overlays are
/// placed and drawn turned (see `sp_result::photo_frame_logic`).
/// Menentukan `project_id` efektif saat mempublikasikan hasil plugin ke `sp_result`:
/// 1. `incoming_project_id` eksplisit bila non-kosong.
/// 2. Lookup `session.project_id` dari SQLite bila `session_id` diberikan.
/// 3. Lookup `aoi.project_id` dari SQLite bila `aoi_id` diberikan.
fn resolve_publish_project_id(
    conn: &mut diesel::sqlite::SqliteConnection,
    incoming_project_id: Option<&str>,
    session_id: Option<&str>,
    aoi_id: Option<&str>,
) -> Option<String> {
    if let Some(pid) = normalize_optional_id(incoming_project_id) {
        return Some(pid);
    }

    if let Some(sid) = normalize_optional_id(session_id) {
        let from_session: Option<String> = session::table
            .filter(session::id.eq(&sid))
            .select(session::project_id)
            .first(conn)
            .optional()
            .ok()
            .flatten();
        if let Some(pid) = normalize_optional_id(from_session.as_deref()) {
            return Some(pid);
        }
    }

    if let Some(aid) = normalize_optional_id(aoi_id) {
        let from_aoi: Option<Option<String>> = aoi::table
            .filter(aoi::id.eq(&aid))
            .select(aoi::project_id)
            .first(conn)
            .optional()
            .ok()
            .flatten();
        if let Some(pid) = normalize_optional_id(from_aoi.flatten().as_deref()) {
            return Some(pid);
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn publish_plugin_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    map_store: tauri::State<'_, crate::modules::module_03::MapStore>,
    result: Value,
    layer_name: Option<String>,
    image_id: Option<String>,
    project_id: Option<String>,
    session_id: Option<String>,
    plugin_id: Option<String>,
    aoi_id: Option<String>,
    aoi_name: Option<String>,
    photo_frame: Option<PhotoFrame>,
) -> Result<Vec<LayerPayload>, CommandError> {
    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;
    let frame = photo_frame.filter(PhotoFrame::is_turned);
    let normalized_session_id = normalize_optional_id(session_id.as_deref());
    let resolved_project_id = map_store.with_db(|conn| {
        Ok::<_, CommandError>(resolve_publish_project_id(
            conn,
            project_id.as_deref(),
            normalized_session_id.as_deref(),
            aoi_id.as_deref(),
        ))
    })?;

    let execution_id = result["execution_id"]
        .as_str()
        .or_else(|| result["job_id"].as_str())
        .unwrap_or("plugin_result")
        .to_string();
    let base_name = layer_name.unwrap_or_else(|| format!("Plugin result: {execution_id}"));

    let artifacts = result["artifacts"].as_object().cloned().unwrap_or_default();
    if artifacts.is_empty() {
        return Err(CommandError {
            code: "NO_MAP_OUTPUT".to_string(),
            message: "This run produced no artifacts to place on the map".to_string(),
        });
    }

    let (payloads, skipped): (Vec<LayerPayload>, Vec<String>) = artifacts.iter().fold(
        (Vec::new(), Vec::new()),
        // Alasan teknis `mut` pada parameter fold: pola standar Rust `Iterator::fold` untuk
        // memindahkan & memperluas akumulator vektor secara zero-copy per artefak.
        |(mut built_ok, mut built_skip), (key, artifact)| {
            let path = artifact["file_path"].as_str().unwrap_or("");
            if path.is_empty() {
                built_skip.push(format!("{key}: missing file_path"));
                return (built_ok, built_skip);
            }
            let rid = layer_id_from(&format!("{execution_id}_{key}"));
            let name = format!("{base_name} · {key}");

            let built = if artifact["format"]
                .as_str()
                .is_some_and(|format| format == "application/geo+json")
                || path.ends_with(".geojson")
            {
                vector_payload(
                    &execution_id,
                    &rid,
                    name,
                    path,
                    &result,
                    resolved_project_id.clone(),
                    normalized_session_id.clone(),
                    aoi_id.as_deref(),
                    aoi_name.as_deref(),
                    frame.as_ref(),
                )
            } else if let Some((raster_path, bounds)) = raster_artifact_for(artifact) {
                raster_payload(
                    &execution_id,
                    &rid,
                    name,
                    &raster_path,
                    bounds,
                    &result,
                    resolved_project_id.clone(),
                    normalized_session_id.clone(),
                    aoi_id.as_deref(),
                    aoi_name.as_deref(),
                    frame.as_ref(),
                )
            } else {
                built_skip.push(format!("{key}: not a georeferenced raster or GeoJSON"));
                return (built_ok, built_skip);
            };

            match built {
                Ok(payload) => built_ok.push(payload),
                Err(error) => built_skip.push(format!("{key}: {}", error.message)),
            }
            (built_ok, built_skip)
        },
    );

    if payloads.is_empty() {
        return Err(CommandError {
            code: "NO_MAP_OUTPUT".to_string(),
            message: format!(
                "No artifact could be placed on the map ({})",
                skipped.join("; ")
            ),
        });
    }

    let saved_layers: Vec<LayerPayload> = payloads
        .into_iter()
        .map(|payload| {
            let saved = map_store.with_db(|conn| {
                crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(
                    conn, &payload,
                )
                .map(|()| payload)
            })?;
            let _ = app.emit("spatial_result:saved", &saved);
            Ok(saved)
        })
        .collect::<Result<Vec<_>, CommandError>>()?;

    // Keep full-image runs so downstream modules (10 & 11) read plugin output
    // instead of recomputing. AOI-scoped runs skip upserting here so they never
    // overwrite whole-image metrics for the same image_id.
    if aoi_id.is_none() {
        if let (Some(image_id), Some(plugin_id)) = (image_id.as_deref(), plugin_id.as_deref()) {
            let conn = state.db.lock().map_err(|_| CommandError {
                code: "STATE_ERROR".to_string(),
                message: "Database lock poisoned while storing the plugin result".to_string(),
            })?;
            let _ = crate::plugin_manager::result_store::upsert_result(
                &conn,
                image_id,
                session_id.as_deref(),
                plugin_id,
                Some(&execution_id),
                &result["metrics"],
                &result["artifacts"],
            );
        }
    }
    Ok(saved_layers)
}

/// Builds a polygon/point layer from a GeoJSON artifact.
#[allow(clippy::too_many_arguments)]
fn vector_payload(
    execution_id: &str,
    layer_id: &str,
    name: String,
    artifact_path: &str,
    result: &Value,
    project_id: Option<String>,
    session_id: Option<String>,
    aoi_id: Option<&str>,
    aoi_name: Option<&str>,
    frame: Option<&PhotoFrame>,
) -> Result<LayerPayload, CommandError> {
    let text = std::fs::read_to_string(artifact_path).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Cannot read artifact '{artifact_path}': {error}"),
    })?;
    let geojson: Value = serde_json::from_str(&text).map_err(|error| CommandError {
        code: "SERIALIZATION_ERROR".to_string(),
        message: format!("Artifact '{artifact_path}' is not valid GeoJSON: {error}"),
    })?;

    let features = geojson["features"].as_array().ok_or_else(|| CommandError {
        code: "INVALID_ARTIFACT".to_string(),
        message: "GeoJSON artifact has no features array".to_string(),
    })?;
    let spatial_results: Vec<SpatialResult> = features
        .iter()
        .map(|feature| match frame {
            Some(frame) => {
                let mut turned = feature.clone();
                if let Some(geometry) = turned.get_mut("geometry") {
                    photo_frame_logic::rotate_geometry(geometry, frame);
                }
                turned
            }
            None => feature.clone(),
        })
        .filter_map(|feature| convert_feature(&feature, execution_id).transpose())
        .collect::<Result<Vec<_>, CommandError>>()?;

    if spatial_results.is_empty() {
        return Err(CommandError {
            code: "EMPTY_ARTIFACT".to_string(),
            message: "GeoJSON artifact contains no features the map can draw".to_string(),
        });
    }

    let fields = select_vector_fields(&spatial_results);
    let extra = build_layer_extra(execution_id, result, aoi_id, aoi_name);

    Ok(LayerPayload {
        layer_id: layer_id.to_string(),
        project_id,
        session_id,
        layer_name: name,
        display_preference: LayerDisplayMode::Polygon {
            color: LAYER_COLOR.to_string(),
            opacity: LAYER_OPACITY,
            image_url: None,
            fields,
        },
        spatial_results,
        updated_at: Some(chrono::Utc::now().to_rfc3339()),
        concurrency_token: None,
        extra,
    })
}

/// Copies a raster artifact into map storage and wraps it as an image overlay.
/// The single spatial result is the overlay's anchor point (its geometry is
/// ignored by the image-overlay renderer).
#[allow(clippy::too_many_arguments)]
fn raster_payload(
    execution_id: &str,
    layer_id: &str,
    name: String,
    raster_path: &str,
    bounds: [f64; 4],
    result: &Value,
    project_id: Option<String>,
    session_id: Option<String>,
    aoi_id: Option<&str>,
    aoi_name: Option<&str>,
    frame: Option<&PhotoFrame>,
) -> Result<LayerPayload, CommandError> {
    let storage_dir = get_global_state().storage_dir.clone();
    let overlays_dir = storage_dir.join("overlays");
    std::fs::create_dir_all(&overlays_dir).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Cannot create '{}': {error}", overlays_dir.display()),
    })?;
    let destination = overlays_dir.join(format!("{layer_id}.png"));
    std::fs::copy(raster_path, &destination).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!(
            "Cannot copy '{raster_path}' to '{}': {error}",
            destination.display()
        ),
    })?;

    let (bounds, rotation_deg) = match frame {
        Some(frame) => {
            let (placed, rotation) = photo_frame_logic::place_raster(bounds, frame);
            (placed, Some(rotation))
        }
        None => (bounds, None),
    };
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    let extra = build_layer_extra(execution_id, result, aoi_id, aoi_name);

    Ok(LayerPayload {
        layer_id: layer_id.to_string(),
        project_id,
        session_id,
        layer_name: name,
        display_preference: LayerDisplayMode::ImageOverlay {
            image_url: format!("map_storage/overlays/{layer_id}.png"),
            opacity: 0.6,
            bounds: [[min_lat, min_lon], [max_lat, max_lon]],
            rotation_deg,
            fields: None,
        },
        spatial_results: vec![SpatialResult {
            source: execution_id.to_string(),
            geometry: SpatialGeometry::Point {
                coordinates: vec![(min_lon + max_lon) / 2.0, (min_lat + max_lat) / 2.0],
            },
            properties: SpatialProperties::Generic(Map::new()),
            image_url: None,
            edited_fields: None,
            extra: Map::new(),
        }],
        updated_at: Some(chrono::Utc::now().to_rfc3339()),
        concurrency_token: None,
        extra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layer_id_is_sanitized_and_bounded() {
        assert_eq!(layer_id_from("exec_123-abc"), "exec_123-abc");
        assert_eq!(layer_id_from("exec/weird id"), "exec_weird_id");
        assert_eq!(layer_id_from(&"x".repeat(100)).len(), 64);
        assert_eq!(layer_id_from(""), "plugin_result");
    }

    #[test]
    fn first_geojson_artifact_is_selected() {
        let result = json!({
            "artifacts": {
                "vegetation_mask": { "file_path": "/tmp/mask.png", "format": "image/png" },
                "coverage_zonation": {
                    "file_path": "/tmp/zonation.geojson",
                    "format": "application/geo+json"
                }
            }
        });
        assert_eq!(
            geojson_artifact_path(&result).as_deref(),
            Some("/tmp/zonation.geojson")
        );
        assert!(geojson_artifact_path(&json!({ "artifacts": {} })).is_none());
    }

    #[test]
    fn raster_artifact_prefers_overlay_and_requires_bounds() {
        let result = json!({
            "artifacts": {
                "vegetation_mask": {
                    "file_path": "/tmp/mask.png",
                    "format": "image/png",
                    "bounds": [115.97, 29.75, 115.98, 29.76]
                },
                "detection_overlay": {
                    "file_path": "/tmp/overlay.png",
                    "format": "image/png",
                    "bounds": [115.97, 29.75, 115.98, 29.76]
                },
                "broken": { "file_path": "/tmp/x.png", "format": "image/png" }
            }
        });
        let (path, bounds) = raster_artifact(&result).unwrap();
        assert_eq!(path, "/tmp/overlay.png");
        assert_eq!(bounds, [115.97, 29.75, 115.98, 29.76]);

        let no_bounds = json!({
            "artifacts": { "mask": { "file_path": "/tmp/m.png", "format": "image/png" } }
        });
        assert!(raster_artifact(&no_bounds).is_none());
    }

    #[test]
    fn polygon_features_convert_with_properties() {
        let feature = json!({
            "type": "Feature",
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]]
            },
            "properties": { "cell_id": "r1c1", "coverage_percentage": 42.5 }
        });
        let converted = convert_feature(&feature, "exec_1").unwrap().unwrap();
        assert_eq!(converted.source, "exec_1");
        assert!(matches!(
            converted.geometry,
            SpatialGeometry::Polygon { .. }
        ));
        match converted.properties {
            SpatialProperties::Generic(properties) => {
                assert_eq!(properties["cell_id"], "r1c1");
            }
            other => panic!("expected generic properties, got {other:?}"),
        }
    }

    #[test]
    fn unsupported_geometry_is_skipped() {
        let feature = json!({ "geometry": { "type": "MultiPoint", "coordinates": [[0.0, 0.0]] } });
        assert!(convert_feature(&feature, "exec_1").unwrap().is_none());
    }

    #[test]
    fn vector_fields_only_use_coverage_schema_for_coverage_features() {
        let cov_feature = json!({
            "type": "Feature",
            "geometry": { "type": "Point", "coordinates": [110.0, -7.0] },
            "properties": { "cell_id": "r0c0", "coverage_percentage": 50.0 }
        });
        let cov = convert_feature(&cov_feature, "exec_cov").unwrap().unwrap();
        assert!(select_vector_fields(&[cov]).is_some());

        let tree_feature = json!({
            "type": "Feature",
            "geometry": { "type": "Point", "coordinates": [110.0, -7.0] },
            "properties": { "tree_id": "t1", "confidence": 0.87 }
        });
        let tree = convert_feature(&tree_feature, "exec_tree")
            .unwrap()
            .unwrap();
        assert!(select_vector_fields(&[tree]).is_none());
    }

    #[test]
    fn layer_extra_includes_aoi_tags_when_present() {
        let result = json!({ "metrics": { "tree_count": 5 } });
        let extra = build_layer_extra("exec_1", &result, Some("aoi_01"), Some("Blok A"));
        assert_eq!(extra["aoi_id"], "aoi_01");
        assert_eq!(extra["aoi_name"], "Blok A");
        assert_eq!(extra["plugin_execution_id"], "exec_1");

        let plain = build_layer_extra("exec_2", &result, None, None);
        assert!(!plain.contains_key("aoi_id"));
        assert!(!plain.contains_key("aoi_name"));
    }

    #[test]
    fn resolve_publish_project_id_falls_back_from_explicit_to_session_to_aoi() {
        use crate::modules::module_03::orm_schema::{aoi, project, session};
        use crate::modules::module_03::tests::open_in_memory_orm_db;

        // Alasan teknis `let mut`: Diesel `SqliteConnection` memerlukan referensi mutable untuk query.
        let mut conn = open_in_memory_orm_db();
        diesel::insert_into(project::table)
            .values((
                project::id.eq("proj_1"),
                project::name.eq("Proyek 1"),
                project::created_at.eq("2026-12-01T00:00:00Z"),
                project::updated_at.eq("2026-12-01T00:00:00Z"),
            ))
            .execute(&mut conn)
            .expect("seed project");
        diesel::insert_into(session::table)
            .values((
                session::id.eq("ses_1"),
                session::project_id.eq("proj_1"),
                session::name.eq("Sesi 1"),
                session::status.eq("active"),
                session::created_at.eq("2026-12-01T00:00:00Z"),
                session::updated_at.eq("2026-12-01T00:00:00Z"),
            ))
            .execute(&mut conn)
            .expect("seed session");
        diesel::insert_into(aoi::table)
            .values((
                aoi::id.eq("aoi_1"),
                aoi::project_id.eq(Some("proj_1")),
                aoi::session_id.eq(Option::<String>::None),
                aoi::name.eq("AOI Ortho"),
                aoi::calculated_area_sq_m.eq(100.0),
                aoi::perimeter_m.eq(40.0),
                aoi::geometry.eq("[]"),
                aoi::created_at.eq("2026-12-01T00:00:00Z"),
                aoi::updated_at.eq("2026-12-01T00:00:00Z"),
            ))
            .execute(&mut conn)
            .expect("seed aoi");

        assert_eq!(
            resolve_publish_project_id(
                &mut conn,
                Some("proj_explicit"),
                Some("ses_1"),
                Some("aoi_1")
            ),
            Some("proj_explicit".to_string())
        );
        assert_eq!(
            resolve_publish_project_id(&mut conn, None, Some("ses_1"), None),
            Some("proj_1".to_string())
        );
        assert_eq!(
            resolve_publish_project_id(&mut conn, Some("  "), None, Some("aoi_1")),
            Some("proj_1".to_string())
        );
        assert_eq!(
            resolve_publish_project_id(&mut conn, None, None, None),
            None
        );
    }
}
