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
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::{Arc, Mutex};
use tauri::Emitter;

/// Where spatial result rows and raster overlay files are persisted.
///
/// Production code uses [`MapPersistTarget::Store`] (Module 3's lazy Diesel
/// [`MapStore`] managed state and `<app-data-dir>/map_storage`); headless tests
/// can pass [`MapPersistTarget::Custom`] with an isolated tempdir and in-memory Diesel DB.
#[derive(Clone)]
pub(crate) enum MapPersistTarget {
    Store(crate::modules::module_03::MapStore),
    #[cfg(test)]
    Custom {
        storage_dir: PathBuf,
        orm_db: Arc<Mutex<diesel::sqlite::SqliteConnection>>,
    },
}

impl MapPersistTarget {
    fn storage_dir(&self) -> PathBuf {
        match self {
            Self::Store(_) => get_global_state().storage_dir.clone(),
            #[cfg(test)]
            Self::Custom { storage_dir, .. } => storage_dir.clone(),
        }
    }

    fn with_conn<T, F>(&self, operation: F) -> Result<T, CommandError>
    where
        F: FnOnce(&mut diesel::sqlite::SqliteConnection) -> Result<T, CommandError>,
    {
        match self {
            Self::Store(store) => store.with_db(operation),
            #[cfg(test)]
            Self::Custom { orm_db, .. } => {
                let mut conn = orm_db.lock().map_err(|e| CommandError {
                    code: "DATABASE_ERROR".to_string(),
                    message: format!("Failed to lock test ORM database: {e}"),
                })?;
                operation(&mut conn)
            }
        }
    }

    fn save_layer(&self, payload: LayerPayload) -> Result<LayerPayload, CommandError> {
        self.with_conn(|conn| {
            crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(conn, &payload)
                .map_err(Into::<CommandError>::into)?;
            Ok(payload)
        })
    }
}

/// Coverage layer styling: green fill, translucent so the basemap shows through.
const LAYER_COLOR: &str = "#1a7f37";
const LAYER_OPACITY: f64 = 0.5;
/// Maximum edge length (px) for map raster overlays saved to `map_storage/overlays/`.
/// Keeps WebView2/Leaflet GPU textures lightweight during zoom transitions while
/// preserving full-resolution artifacts in the plugin job directory.
const MAX_OVERLAY_PREVIEW_DIM: u32 = 2048;

/// Inclusive `(min_x, min_y, max_x, max_y)` bounding box of non-transparent (`alpha > 0`) pixels.
/// Returns `None` when the image is empty or completely transparent. Pure.
fn opaque_pixel_bbox(rgba: &image::RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    rgba.enumerate_pixels()
        .filter(|(_, _, px)| px[3] > 0)
        .fold(None, |acc, (x, y, _)| match acc {
            None => Some((x, y, x, y)),
            Some((x0, y0, x1, y1)) => Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y))),
        })
}

/// Maps an inclusive pixel rectangle `(min_x..=max_x, min_y..=max_y)` inside a
/// `width × height` north-up raster onto its exact WGS84 `[min_lon, min_lat, max_lon, max_lat]` sub-box. Pure.
fn sub_bounds_for_crop(
    bounds: [f64; 4],
    width: u32,
    height: u32,
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
) -> [f64; 4] {
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    let w = f64::from(width.max(1));
    let h = f64::from(height.max(1));
    let lon_span = max_lon - min_lon;
    let lat_span = max_lat - min_lat;
    [
        min_lon + (f64::from(min_x) / w) * lon_span,
        max_lat - (f64::from(max_y + 1) / h) * lat_span,
        min_lon + (f64::from(max_x + 1) / w) * lon_span,
        max_lat - (f64::from(min_y) / h) * lat_span,
    ]
}

/// Returns proportionally scaled `(new_w, new_h)` when either dimension exceeds `max_dim`. Pure.
fn capped_overlay_dimensions(width: u32, height: u32, max_dim: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    if longest <= max_dim || max_dim == 0 || width == 0 || height == 0 {
        return None;
    }
    let scale = f64::from(max_dim) / f64::from(longest);
    let new_w = ((f64::from(width) * scale).round() as u32).max(1);
    let new_h = ((f64::from(height) * scale).round() as u32).max(1);
    Some((new_w, new_h))
}

/// Copies or optimizes a raster overlay into `temp_destination`, trimming empty
/// transparent borders (adjusting `bounds` proportionally) and capping preview
/// dimensions to [`MAX_OVERLAY_PREVIEW_DIM`]. Falls back to a raw copy if the
/// source file cannot be decoded as an image.
fn write_optimized_overlay(
    raster_path: &str,
    temp_destination: &Path,
    bounds: [f64; 4],
) -> Result<[f64; 4], CommandError> {
    let copy_raw = || -> Result<[f64; 4], CommandError> {
        std::fs::copy(raster_path, temp_destination).map_err(|error| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!(
                "Cannot copy '{raster_path}' to '{}': {error}",
                temp_destination.display()
            ),
        })?;
        Ok(bounds)
    };

    let Ok(decoded) = image::open(raster_path) else {
        return copy_raw();
    };

    let rgba = decoded.to_rgba8();
    let (orig_w, orig_h) = rgba.dimensions();
    let (cropped_img, next_bounds, was_cropped) = match opaque_pixel_bbox(&rgba) {
        Some((x0, y0, x1, y1)) if x0 > 0 || y0 > 0 || x1 + 1 < orig_w || y1 + 1 < orig_h => {
            let crop_w = x1 - x0 + 1;
            let crop_h = y1 - y0 + 1;
            let sub = image::imageops::crop_imm(&rgba, x0, y0, crop_w, crop_h).to_image();
            let sub_bounds = sub_bounds_for_crop(bounds, orig_w, orig_h, x0, y0, x1, y1);
            (sub, sub_bounds, true)
        }
        _ => (rgba, bounds, false),
    };

    let (final_img, was_resized) = match capped_overlay_dimensions(
        cropped_img.width(),
        cropped_img.height(),
        MAX_OVERLAY_PREVIEW_DIM,
    ) {
        Some((nw, nh)) => (
            image::imageops::resize(&cropped_img, nw, nh, image::imageops::FilterType::Nearest),
            true,
        ),
        None => (cropped_img, false),
    };

    if !was_cropped && !was_resized {
        return copy_raw();
    }

    final_img
        .save_with_format(temp_destination, image::ImageFormat::Png)
        .map_err(|error| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!(
                "Cannot write optimized overlay '{}': {error}",
                temp_destination.display()
            ),
        })?;
    Ok(next_bounds)
}

/// Sanitizes one character for spatial-result layer identifiers. Pure.
fn sanitize_id_char(c: char) -> char {
    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
        c
    } else {
        '_'
    }
}

/// Sanitizes a plugin execution id into a valid spatial-result layer id.
fn layer_id_from(execution_id: &str) -> String {
    let sanitized: String = execution_id
        .chars()
        .map(sanitize_id_char)
        .take(64)
        .collect();
    if sanitized.is_empty() {
        "plugin_result".to_string()
    } else {
        sanitized
    }
}

/// Derives a deterministic, collision-resistant spatial-result layer ID (`<= 64` ASCII chars).
///
/// When both `image_id` and `plugin_id` are non-empty, returns
/// `sp_<img8>_<hash16>_<sanitized_key>` using SHA-256 over `(image_id, plugin_id, key)` so
/// re-running the same plugin on the same image updates its existing layer in place rather
/// than creating duplicate layers. Otherwise falls back to `layer_id_from("{execution_id}_{key}")`.
///
/// # Purity
/// Pure deterministic transformation over string slices; zero I/O, zero side effects.
pub(crate) fn artifact_layer_id(
    execution_id: &str,
    image_id: Option<&str>,
    plugin_id: Option<&str>,
    key: &str,
) -> String {
    match (
        image_id.map(str::trim).filter(|s| !s.is_empty()),
        plugin_id.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(img_id), Some(plug_id)) => {
            let img8: String = img_id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(8)
                .collect();
            let img_part = if img8.is_empty() { "img" } else { &img8 };

            let mut hasher = Sha256::new();
            hasher.update(img_id.as_bytes());
            hasher.update(b"\0");
            hasher.update(plug_id.as_bytes());
            hasher.update(b"\0");
            hasher.update(key.as_bytes());
            let digest = hasher.finalize();
            let hash16: String = digest[..8]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();

            let sanitized_key: String = key.chars().map(sanitize_id_char).collect();

            layer_id_from(&format!("sp_{img_part}_{hash16}_{sanitized_key}"))
        }
        _ => layer_id_from(&format!("{execution_id}_{key}")),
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

/// Classification of one plugin artifact for map publishing.
enum ArtifactSpec {
    GeoJson { path: String },
    Raster { path: String, bounds: [f64; 4] },
}

/// Classifies one raw plugin artifact entry into a publishable [`ArtifactSpec`]
/// or a human-readable skip reason. Pure.
fn classify_artifact(key: &str, artifact: &Value) -> Result<ArtifactSpec, String> {
    let path = artifact["file_path"].as_str().unwrap_or("");
    if path.is_empty() {
        return Err(format!("{key}: missing file_path"));
    }
    if artifact["format"]
        .as_str()
        .is_some_and(|format| format == "application/geo+json")
        || path.ends_with(".geojson")
    {
        Ok(ArtifactSpec::GeoJson {
            path: path.to_string(),
        })
    } else if let Some((raster_path, bounds)) = raster_artifact_for(artifact) {
        Ok(ArtifactSpec::Raster {
            path: raster_path,
            bounds,
        })
    } else {
        Err(format!("{key}: not a georeferenced raster or GeoJSON"))
    }
}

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
/// Determines the effective `project_id` when publishing plugin results to `sp_result`:
/// 1. Explicit `incoming_project_id` if non-empty.
/// 2. Lookup of `session.project_id` in SQLite when `session_id` is provided.
/// 3. Lookup of `aoi.project_id` in SQLite when `aoi_id` is provided.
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
    result_store: tauri::State<'_, crate::plugin_manager::result_store::ResultStore>,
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
    publish_plugin_run_with_target(
        Some(&app),
        &result_store,
        &MapPersistTarget::Store(map_store.inner().clone()),
        &result,
        layer_name,
        image_id.as_deref(),
        project_id.as_deref(),
        session_id.as_deref(),
        plugin_id.as_deref(),
        aoi_id.as_deref(),
        aoi_name.as_deref(),
        photo_frame,
    )
}

/// Persists full-image metrics into SQLite `plugin_image_result` (when `aoi_id`
/// is `None`, even if no map layers can be drawn) and publishes all drawable
/// GeoJSON / georeferenced raster artifacts into `target`.
///
/// # Purity
/// Imperative shell: writes to SQLite (`ResultStore` + Module 3 Diesel DB), copies
/// raster overlays atomically into `storage_dir/overlays`, and emits IPC events.
#[allow(clippy::too_many_arguments)]
pub(crate) fn publish_plugin_run_with_target(
    app: Option<&tauri::AppHandle>,
    result_store: &crate::plugin_manager::result_store::ResultStore,
    target: &MapPersistTarget,
    result: &Value,
    layer_name: Option<String>,
    image_id: Option<&str>,
    project_id: Option<&str>,
    session_id: Option<&str>,
    plugin_id: Option<&str>,
    aoi_id: Option<&str>,
    aoi_name: Option<&str>,
    photo_frame: Option<PhotoFrame>,
) -> Result<Vec<LayerPayload>, CommandError> {
    let execution_id = result["execution_id"]
        .as_str()
        .or_else(|| result["job_id"].as_str())
        .unwrap_or("plugin_result")
        .to_string();
    let base_name = layer_name.unwrap_or_else(|| format!("Plugin result: {execution_id}"));
    let frame = photo_frame.filter(PhotoFrame::is_turned);
    let normalized_session_id = normalize_optional_id(session_id);
    let resolved_project_id = target.with_conn(|conn| {
        Ok(resolve_publish_project_id(
            conn,
            project_id,
            normalized_session_id.as_deref(),
            aoi_id,
        ))
    })?;

    // Keep full-image runs in `plugin_image_result` BEFORE checking for map output,
    // so valid runs with 0 map geometry (e.g. `tree_count: 0` or non-geotagged images)
    // still populate Module 10 (Temporal Change) and Module 11 (Dashboard).
    // AOI-scoped runs skip upserting here so they never overwrite whole-image metrics.
    if aoi_id.is_none() {
        if let (Some(img_id), Some(plug_id)) = (
            image_id.map(str::trim).filter(|s| !s.is_empty()),
            plugin_id.map(str::trim).filter(|s| !s.is_empty()),
        ) {
            result_store
                .upsert_result(
                    img_id,
                    session_id,
                    plug_id,
                    Some(&execution_id),
                    &result["metrics"],
                    &result["artifacts"],
                )
                .map_err(|err| CommandError {
                    code: "DB_ERROR".to_string(),
                    message: format!("Failed to store plugin result metrics: {err}"),
                })?;
        }
    }

    let artifacts = result["artifacts"].as_object().cloned().unwrap_or_default();
    if artifacts.is_empty() {
        return Err(CommandError {
            code: "NO_MAP_OUTPUT".to_string(),
            message: "This run produced no artifacts to place on the map".to_string(),
        });
    }

    let storage_dir = target.storage_dir();
    let (payloads, skipped): (Vec<LayerPayload>, Vec<String>) = artifacts.iter().fold(
        (Vec::new(), Vec::new()),
        |(mut payloads, mut skipped), (key, artifact)| {
            // Full-image runs use deterministic per-(image, plugin, artifact) IDs so
            // re-running updates in place without duplicating layers; AOI-scoped runs
            // keep per-execution IDs so multiple AOIs on one image stay distinct.
            let rid = if aoi_id.is_some() {
                layer_id_from(&format!("{execution_id}_{key}"))
            } else {
                artifact_layer_id(&execution_id, image_id, plugin_id, key)
            };
            let name = format!("{base_name} · {key}");
            let built = classify_artifact(key, artifact).and_then(|spec| match spec {
                ArtifactSpec::GeoJson { path } => vector_payload(
                    &execution_id,
                    &rid,
                    name,
                    &path,
                    result,
                    resolved_project_id.clone(),
                    normalized_session_id.clone(),
                    aoi_id,
                    aoi_name,
                    frame.as_ref(),
                )
                .map_err(|error| format!("{key}: {}", error.message)),
                ArtifactSpec::Raster { path, bounds } => raster_payload(
                    &storage_dir,
                    &execution_id,
                    &rid,
                    name,
                    &path,
                    bounds,
                    result,
                    resolved_project_id.clone(),
                    normalized_session_id.clone(),
                    aoi_id,
                    aoi_name,
                    frame.as_ref(),
                )
                .map_err(|error| format!("{key}: {}", error.message)),
            });

            match built {
                Ok(payload) => payloads.push(payload),
                Err(reason) => skipped.push(reason),
            }
            (payloads, skipped)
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
            let saved = target.save_layer(payload)?;
            if let Some(app_handle) = app {
                let _ = app_handle.emit("spatial_result:saved", &saved);
            }
            Ok(saved)
        })
        .collect::<Result<Vec<_>, CommandError>>()?;

    Ok(saved_layers)
}

/// Picks the layer's default display mode from the published vector geometries
/// so Point and LineString artifacts are not mislabeled as Polygon layers.
fn vector_display_preference(
    spatial_results: &[SpatialResult],
    fields: Option<Vec<FieldDef>>,
) -> LayerDisplayMode {
    if spatial_results
        .iter()
        .all(|r| matches!(r.geometry, SpatialGeometry::Point { .. }))
    {
        return LayerDisplayMode::Point {
            color: LAYER_COLOR.to_string(),
            icon: String::new(),
            image_url: None,
            fields,
        };
    }
    if spatial_results
        .iter()
        .all(|r| matches!(r.geometry, SpatialGeometry::LineString { .. }))
    {
        return LayerDisplayMode::Line {
            color: LAYER_COLOR.to_string(),
            weight: 3.0,
            image_url: None,
            fields,
        };
    }
    LayerDisplayMode::Polygon {
        color: LAYER_COLOR.to_string(),
        opacity: LAYER_OPACITY,
        image_url: None,
        fields,
    }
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
        display_preference: vector_display_preference(&spatial_results, fields),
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
    storage_dir: &Path,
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
    let overlays_dir = storage_dir.join("overlays");
    std::fs::create_dir_all(&overlays_dir).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Cannot create '{}': {error}", overlays_dir.display()),
    })?;
    let destination = overlays_dir.join(format!("{layer_id}.png"));
    let temp_destination = overlays_dir.join(format!("{layer_id}.{}.tmp", uuid::Uuid::new_v4()));
    let bounds = write_optimized_overlay(raster_path, &temp_destination, bounds)?;
    if let Err(error) = std::fs::rename(&temp_destination, &destination) {
        let _ = std::fs::remove_file(&temp_destination);
        return Err(CommandError {
            code: "IO_ERROR".to_string(),
            message: format!(
                "Cannot atomically replace overlay '{}': {error}",
                destination.display()
            ),
        });
    }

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
    fn artifact_layer_id_is_deterministic_bounded_and_unique_per_image_plugin_key() {
        let id_run1 = artifact_layer_id(
            "exec_20261201_11111111",
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("vegetation-coverage-analytics"),
            "coverage_zonation",
        );
        let id_run2 = artifact_layer_id(
            "exec_20261202_99999999",
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("vegetation-coverage-analytics"),
            "coverage_zonation",
        );
        assert_eq!(
            id_run1, id_run2,
            "re-running same (image, plugin, key) must produce identical layer_id"
        );
        assert!(id_run1.starts_with("sp_550e8400_"));
        assert!(id_run1.len() <= 64);
        assert!(id_run1
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));

        let other_key = artifact_layer_id(
            "exec_20261201_11111111",
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("vegetation-coverage-analytics"),
            "vegetation_mask",
        );
        let other_plugin = artifact_layer_id(
            "exec_20261201_11111111",
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("rgb-vegetation-detection"),
            "coverage_zonation",
        );
        let other_image = artifact_layer_id(
            "exec_20261201_11111111",
            Some("660e8400-e29b-41d4-a716-446655440000"),
            Some("vegetation-coverage-analytics"),
            "coverage_zonation",
        );
        assert_ne!(id_run1, other_key);
        assert_ne!(id_run1, other_plugin);
        assert_ne!(id_run1, other_image);

        // Long artifact keys stay <= 64 chars while keeping hash prefix intact
        let long_key = "a_very_long_artifact_name_that_exceeds_sixty_four_characters_by_far";
        let long_id = artifact_layer_id(
            "exec_1",
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("my-plugin"),
            long_key,
        );
        assert_eq!(long_id.len(), 64);

        // Fallback when image_id or plugin_id is missing
        assert_eq!(
            artifact_layer_id("exec_abc", None, Some("p"), "mask"),
            "exec_abc_mask"
        );
        assert_eq!(
            artifact_layer_id("exec_abc", Some("img"), None, "mask"),
            "exec_abc_mask"
        );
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

        // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference for queries.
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

    #[test]
    fn opaque_bbox_and_sub_bounds_trim_transparent_margins_precisely() {
        let mut img = image::RgbaImage::from_pixel(10, 8, image::Rgba([0, 0, 0, 0]));
        img.put_pixel(2, 1, image::Rgba([100, 150, 200, 255]));
        img.put_pixel(6, 5, image::Rgba([100, 150, 200, 255]));

        let bbox = opaque_pixel_bbox(&img).expect("non-empty bbox");
        assert_eq!(bbox, (2, 1, 6, 5));

        let sub = sub_bounds_for_crop([100.0, -2.0, 110.0, 6.0], 10, 8, 2, 1, 6, 5);
        assert!((sub[0] - 102.0).abs() < 1e-12);
        assert!((sub[1] - 0.0).abs() < 1e-12);
        assert!((sub[2] - 107.0).abs() < 1e-12);
        assert!((sub[3] - 5.0).abs() < 1e-12);

        // Full-frame crop preserves exact original bounds
        let full = sub_bounds_for_crop([100.0, -2.0, 110.0, 6.0], 10, 8, 0, 0, 9, 7);
        assert_eq!(full, [100.0, -2.0, 110.0, 6.0]);

        // All-transparent image yields None
        let empty = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 0]));
        assert!(opaque_pixel_bbox(&empty).is_none());
    }

    #[test]
    fn capped_overlay_dimensions_scales_only_oversized_rasters() {
        assert_eq!(capped_overlay_dimensions(1000, 800, 2048), None);
        assert_eq!(capped_overlay_dimensions(2048, 1536, 2048), None);
        assert_eq!(
            capped_overlay_dimensions(4096, 3072, 2048),
            Some((2048, 1536))
        );
        assert_eq!(
            capped_overlay_dimensions(3000, 4000, 2000),
            Some((1500, 2000))
        );
    }

    #[test]
    fn vector_display_preference_matches_feature_geometry_type() {
        let make_result = |geometry: SpatialGeometry| SpatialResult {
            source: "test".to_string(),
            geometry,
            properties: SpatialProperties::Generic(serde_json::Map::new()),
            image_url: None,
            edited_fields: None,
            extra: serde_json::Map::new(),
        };

        let point = make_result(SpatialGeometry::Point {
            coordinates: vec![116.85, -1.24],
        });
        assert!(matches!(
            vector_display_preference(std::slice::from_ref(&point), None),
            LayerDisplayMode::Point { .. }
        ));

        let line = make_result(SpatialGeometry::LineString {
            coordinates: vec![vec![116.85, -1.24], vec![116.86, -1.25]],
        });
        assert!(matches!(
            vector_display_preference(&[line], None),
            LayerDisplayMode::Line { .. }
        ));

        let polygon = make_result(SpatialGeometry::Polygon {
            coordinates: vec![vec![
                vec![116.85, -1.24],
                vec![116.86, -1.24],
                vec![116.86, -1.25],
                vec![116.85, -1.24],
            ]],
        });
        assert!(matches!(
            vector_display_preference(std::slice::from_ref(&polygon), None),
            LayerDisplayMode::Polygon { .. }
        ));
        // Mixed geometries fall back to Polygon
        assert!(matches!(
            vector_display_preference(&[point, polygon], None),
            LayerDisplayMode::Polygon { .. }
        ));
    }
}
