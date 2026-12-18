//! I/O edge, payload parsing, pipeline orchestration, and artifact emission.
//!
//! Keeps impure file operations, environment variables, and timestamps isolated
//! from the pure analytical core.

use image::{DynamicImage, RgbaImage};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tokio::fs;

use crate::contract_check::{check_image_integrity, validate_parameters, MANIFEST_YAML};
use crate::coverage::{area_metrics, calculate_coverage, classify_coverage};
use crate::geo::{number_param, resolve_bounds, resolve_gsd};
use crate::indices::{default_threshold, mask_from_rgb};
use crate::plots::{
    calculate_plot_coverage, compare_plots, parse_plots, plots_geojson, polygon_pixel_mask,
};
use crate::types::{
    BinaryMask, Coverage, GridCell, PlotResult, PluginError, Result, RgbArray, VALID_METHODS,
};
use crate::zonation::{generate_zonation, round6, zonation_geojson};

/// Reads an image into normalized RGB. I/O edge.
pub async fn load_image(image_path: &str) -> Result<RgbArray> {
    if !fs::metadata(image_path).await.is_ok_and(|m| m.is_file()) {
        return Err(PluginError::FileNotFound(format!(
            "Image file not found: {image_path}"
        )));
    }
    let bytes = fs::read(image_path)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?;
    check_image_integrity(&bytes).map_err(PluginError::Value)?;
    let img = tokio::task::spawn_blocking(move || image::load_from_memory(&bytes))
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?
        .map_err(|e| PluginError::Io(e.to_string()))?;
    rgb_from_dynamic(img)
}

/// Converts a decoded image into a Module 4 RGB array (0..255 channels). Pure.
pub fn rgb_from_dynamic(image: DynamicImage) -> Result<RgbArray> {
    let rgb = image.to_rgb8();
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    if width == 0 || height == 0 {
        return Err(PluginError::Value("image has no pixels".into()));
    }
    let pixels = rgb
        .pixels()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    Ok(RgbArray {
        width,
        height,
        pixels,
    })
}

// Referensi: Chen et al. (2024), Frontiers in Environmental Science 12, 1439045 (hal. 5, Pers. 4-5).
// Konvensi mask biner vegetasi: piksel non-nol (255) = vegetasi, nol (0) = non-vegetasi.
/// Reads a mask PNG from disk (any non-zero pixel counts as vegetation). I/O edge.
pub async fn load_mask_file(mask_path: &str) -> Result<BinaryMask> {
    if !fs::metadata(mask_path).await.is_ok_and(|m| m.is_file()) {
        return Err(PluginError::FileNotFound(format!(
            "Module 4 vegetation mask file not found: '{mask_path}'. Please ensure Module 4 (Vegetation Detection) has been executed."
        )));
    }
    let bytes = fs::read(mask_path)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?;
    let img = tokio::task::spawn_blocking(move || image::load_from_memory(&bytes))
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?
        .map_err(|e| PluginError::Io(e.to_string()))?;
    let luma = img.to_luma8();
    let (width, height) = (luma.width() as usize, luma.height() as usize);
    let data = luma.pixels().map(|p| u8::from(p[0] > 0)).collect();
    Ok(BinaryMask {
        width,
        height,
        data,
    })
}

/// Writes the binary mask as a tinted RGBA PNG (transparent where clear or
/// outside the optional AOI selector) so the overlay never hides the basemap.
/// I/O edge.
pub async fn write_mask_png(mask: &BinaryMask, keep: Option<&[bool]>, path: &str) -> Result<()> {
    let rgba: Vec<u8> = mask
        .data
        .iter()
        .enumerate()
        .flat_map(|(i, &hit)| {
            let in_scope = keep.is_none_or(|selector| selector.get(i).copied().unwrap_or(false));
            if hit == 0 || !in_scope {
                [0, 0, 0, 0]
            } else {
                [42, 160, 70, 210]
            }
        })
        .collect();
    let img = RgbaImage::from_raw(mask.width as u32, mask.height as u32, rgba)
        .ok_or_else(|| PluginError::Value("mask size does not match image size".into()))?;
    let out_path = path.to_string();
    tokio::task::spawn_blocking(move || img.save(&out_path))
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?
        .map_err(|e| PluginError::Io(e.to_string()))
}

/// Writes pretty JSON to disk. I/O edge.
pub async fn write_json_file(path: &Path, value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| PluginError::Io(e.to_string()))?;
    fs::write(path, text)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))
}

/// Writes YAML to disk. I/O edge.
pub async fn write_yaml_file(path: &Path, value: &Value) -> Result<()> {
    let text = serde_yaml::to_string(value).map_err(|e| PluginError::Io(e.to_string()))?;
    fs::write(path, text)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))
}

async fn read_yaml_candidate(path: Option<PathBuf>) -> Option<Value> {
    let text = fs::read_to_string(path?).await.ok()?;
    serde_yaml::from_str::<Value>(&text).ok()
}

/// Manifest identity for the healthcheck payload.
pub async fn load_manifest_metadata() -> (String, String) {
    let fallback = (
        "vegetation-coverage-analytics".to_string(),
        env!("CARGO_PKG_VERSION").to_string(),
    );
    let c0 = std::env::current_dir().ok().map(|d| d.join("plugin.yaml"));
    let c1 = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("plugin.yaml")));
    let c2 = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.yaml"));
    let value = match read_yaml_candidate(c0).await {
        Some(v) => Some(v),
        None => match read_yaml_candidate(c1).await {
            Some(v) => Some(v),
            None => read_yaml_candidate(c2).await,
        },
    };
    let Some(value) = value else {
        return fallback;
    };
    (
        value["metadata"]["id"]
            .as_str()
            .unwrap_or(&fallback.0)
            .to_string(),
        value["metadata"]["version"]
            .as_str()
            .unwrap_or(&fallback.1)
            .to_string(),
    )
}

/// Healthcheck payload printed for `--healthcheck`.
pub async fn healthcheck_info() -> Value {
    let (plugin_id, version) = load_manifest_metadata().await;
    json!({
        "status": "healthy",
        "plugin_id": plugin_id,
        "version": version,
        "runtime": "rust",
        "dependencies": { "image": "available", "serde_json": "available", "rgb_vegetation": "available" },
    })
}

/// Threshold from the `threshold_value` parameter, or the method's default.
pub fn resolve_threshold(parameters: &Value, method: &str) -> f64 {
    number_param(parameters, "threshold_value").unwrap_or_else(|| default_threshold(method))
}

/// Resolves `grid_size`: positive values are honoured; `0` or omitted defaults
/// to `1` (1×1) when an AOI is present and `4` (4×4) for whole photos. Pure.
pub fn resolve_grid_size(parameters: &Value, has_aoi: bool) -> usize {
    match number_param(parameters, "grid_size") {
        Some(n) if n >= 1.0 => n as usize,
        _ if has_aoi => 1,
        _ => 4,
    }
}

/// Folder for outputs: the payload's `output_dir`, or the folder of the output file. Creates it if needed.
pub async fn resolve_output_dir(payload: &Value, output_path: &Path) -> Result<PathBuf> {
    let fallback = std::path::absolute(output_path)
        .map_err(|e| PluginError::Io(e.to_string()))?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let raw = payload["output_dir"].as_str().unwrap_or("");
    let dir = if raw.trim().is_empty() {
        fallback
    } else {
        PathBuf::from(raw)
    };
    fs::create_dir_all(&dir)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?;
    Ok(dir)
}

/// Artifact entry for an output file, with its format and optional bounds.
pub fn artifact(path: &Path, format: &str, bounds: Option<[f64; 4]>) -> Value {
    let base = [
        (
            "file_path".to_string(),
            json!(path.to_string_lossy().into_owned()),
        ),
        ("format".to_string(), json!(format)),
    ];
    let optional_bounds = bounds.map(|b| ("bounds".to_string(), json!(b)));
    Value::Object(base.into_iter().chain(optional_bounds).collect())
}

/// Loads the vegetation mask from a file or derives it from the image, and names its source.
pub async fn resolve_mask(payload: &Value, parameters: &Value) -> Result<(BinaryMask, String)> {
    let explicit_source = parameters["mask_source"].as_str();
    let mask_path = parameters["mask_path"].as_str().unwrap_or("").trim();

    // 1. If caller explicitly requested mask_source, respect that choice.
    // 2. If mask_source is omitted (e.g. caller passed {} like in AnalysePlotsDialog):
    //    - If mask_path is provided, use "file".
    //    - Otherwise, gracefully fallback to "auto" so plot analysis is never blocked.
    let source = match explicit_source {
        Some(s) => s,
        None if !mask_path.is_empty() => "file",
        None => "auto",
    };

    match source {
        "file" => {
            if mask_path.is_empty() {
                return Err(PluginError::Value(
                    "mask_source is 'file' but mask_path is empty. Module 5 requires the vegetation mask PNG produced by Module 4 (Vegetation Detection). Please provide mask_path or switch to 'auto' for standalone fallback.".into(),
                ));
            }
            Ok((load_mask_file(mask_path).await?, "file".into()))
        }
        "auto" => {
            let image_path = payload["target"]["image_path"].as_str().unwrap_or("");
            let method = parameters["method"].as_str().unwrap_or("ExG");
            if !VALID_METHODS.contains(&method) {
                return Err(PluginError::Value(format!("Unknown method: {method}")));
            }
            let rgb = load_image(image_path).await?;
            let threshold = resolve_threshold(parameters, method);
            Ok((mask_from_rgb(&rgb, method, threshold)?, "auto".into()))
        }
        other => Err(PluginError::Value(format!(
            "mask_source must be 'file' or 'auto', got {other:?}"
        ))),
    }
}

/// Pipeline from payload to successful result JSON.
pub async fn analyze(payload: &Value, output_path: &Path, start: Instant) -> Result<Value> {
    let exec_id = payload["execution_id"].as_str().unwrap_or("exec_unknown");
    let output_dir = resolve_output_dir(payload, output_path).await?;
    let parameters = &payload["parameters"];
    validate_parameters(MANIFEST_YAML, parameters).map_err(PluginError::Value)?;
    let metadata = &payload["target"]["metadata"];

    let (mask, mask_source) = resolve_mask(payload, parameters).await?;
    if mask.is_empty() {
        return Err(PluginError::Value("vegetation mask is empty".into()));
    }

    let gsd_m = resolve_gsd(parameters, metadata);
    let bounds = resolve_bounds(
        payload,
        parameters,
        metadata,
        gsd_m,
        mask.width,
        mask.height,
    );
    let aoi = aap_geo::aoi_ring(payload);
    let keep = aoi
        .as_ref()
        .and_then(|ring| bounds.map(|b| polygon_pixel_mask(b, mask.width, mask.height, ring)));

    let base_warnings = [
        gsd_m
            .is_none()
            .then(|| "no ground sample distance available; area metrics omitted".to_string()),
        bounds
            .is_none()
            .then(|| "no georeference available; vector artifacts omitted".to_string()),
        (aoi.is_some() && keep.is_none())
            .then(|| "AOI ignored because the image has no georeference".to_string()),
    ]
    .into_iter()
    .flatten();

    let low_threshold = number_param(parameters, "low_threshold").unwrap_or(20.0);
    let medium_threshold = number_param(parameters, "medium_threshold").unwrap_or(50.0);
    let grid_size = resolve_grid_size(parameters, aoi.is_some());

    // Areas must follow the extent actually used: with an explicit bounds
    // override the pixel scale comes from that rectangle, not from altitude.
    let area_gsd = bounds
        .filter(|_| aap_geo::parse_bounds_value(&parameters["image_bounds"]).is_some())
        .and_then(|b| {
            let (width_m, height_m) = aap_geo::ground_size_m(b);
            let pixels = (mask.width * mask.height) as f64;
            (pixels > 0.0).then(|| (width_m * height_m / pixels).sqrt())
        })
        .or(gsd_m);

    let coverage = calculate_coverage(&mask, keep.as_deref());
    let (vegetation_area_sqm, total_area_sqm) = area_metrics(&coverage, area_gsd);
    let classification = classify_coverage(
        coverage.coverage_percentage,
        low_threshold,
        medium_threshold,
    )?;
    let cells = generate_zonation(&mask, keep.as_deref(), grid_size)?;

    let (plots, plot_rings, plot_warnings) = match (parse_plots(parameters), bounds) {
        (Err(message), _) => (Vec::new(), Vec::new(), vec![message]),
        (Ok(requests), None) => (
            Vec::new(),
            Vec::new(),
            (!requests.is_empty())
                .then(|| "plots ignored because the image has no georeference".to_string())
                .into_iter()
                .collect(),
        ),
        (Ok(requests), Some(b)) => requests.into_iter().fold(
            (Vec::new(), Vec::new(), Vec::new()),
            |(plots, rings, warns), request| match calculate_plot_coverage(
                &mask,
                b,
                &request.plot_id,
                &request.ring,
                area_gsd,
                low_threshold,
                medium_threshold,
            ) {
                Ok(result) => (
                    plots.into_iter().chain(std::iter::once(result)).collect(),
                    rings
                        .into_iter()
                        .chain(std::iter::once((request.plot_id, request.ring)))
                        .collect(),
                    warns,
                ),
                Err(e) => (
                    plots,
                    rings,
                    warns
                        .into_iter()
                        .chain(std::iter::once(e.to_string()))
                        .collect(),
                ),
            },
        ),
    };
    let warnings: Vec<String> = base_warnings.chain(plot_warnings).collect();

    finish(
        exec_id,
        start,
        &output_dir,
        &mask,
        keep.as_deref(),
        aoi.as_deref(),
        bounds,
        &coverage,
        (vegetation_area_sqm, total_area_sqm),
        &classification,
        area_gsd,
        mask_source,
        &cells,
        low_threshold,
        medium_threshold,
        plots,
        plot_rings,
        warnings,
    )
    .await
}

/// Assembles artifacts and the result JSON once every computation succeeded.
#[allow(clippy::too_many_arguments)]
pub async fn finish(
    exec_id: &str,
    start: Instant,
    output_dir: &Path,
    mask: &BinaryMask,
    keep: Option<&[bool]>,
    aoi: Option<&[(f64, f64)]>,
    bounds: Option<[f64; 4]>,
    coverage: &Coverage,
    areas: (Option<f64>, Option<f64>),
    classification: &str,
    gsd_m: Option<f64>,
    mask_source: String,
    cells: &[GridCell],
    low_threshold: f64,
    medium_threshold: f64,
    plots: Vec<PlotResult>,
    plot_rings: Vec<(String, Vec<(f64, f64)>)>,
    warnings: Vec<String>,
) -> Result<Value> {
    let (zonation_entry, plots_entry, active_grid_cells) = if let Some(b) = bounds {
        let zonation_path = output_dir.join(format!("{exec_id}_coverage_zonation.geojson"));
        let zonation = zonation_geojson(
            cells,
            b,
            mask.width,
            mask.height,
            low_threshold,
            medium_threshold,
            gsd_m,
            aoi,
        )?;
        let emitted_cells = zonation["features"].as_array().map_or(0, Vec::len);
        write_json_file(&zonation_path, &zonation).await?;
        let zon_art = (
            "coverage_zonation".to_string(),
            artifact(&zonation_path, "application/geo+json", Some(b)),
        );
        let plots_art = if !plots.is_empty() {
            let plots_path = output_dir.join(format!("{exec_id}_plot_coverage.geojson"));
            write_json_file(&plots_path, &plots_geojson(&plots, &plot_rings)).await?;
            Some((
                "plot_coverage".to_string(),
                artifact(&plots_path, "application/geo+json", Some(b)),
            ))
        } else {
            None
        };
        (Some(zon_art), plots_art, emitted_cells)
    } else {
        (
            None,
            None,
            cells
                .iter()
                .filter(|cell| cell.coverage.total_pixels > 0)
                .count(),
        )
    };

    // Skip echoing `vegetation_mask` when reading an upstream file mask without an AOI
    // to avoid duplicating the producer's overlay layer in Map Explorer.
    let mask_entry = if mask_source != "file" || aoi.is_some() {
        let mask_path = output_dir.join(format!("{exec_id}_vegetation_mask.png"));
        write_mask_png(mask, keep, &mask_path.to_string_lossy()).await?;
        Some((
            "vegetation_mask".to_string(),
            artifact(&mask_path, "image/png", bounds),
        ))
    } else {
        None
    };
    let artifacts: Map<String, Value> = [zonation_entry, plots_entry, mask_entry]
        .into_iter()
        .flatten()
        .collect();

    let comparison = compare_plots(&plots);
    let status = if warnings.is_empty() {
        "success"
    } else {
        "warning"
    };
    let duration_ms = start.elapsed().as_millis() as u64;

    Ok(json!({
        "execution_id": exec_id,
        "status": status,
        "execution_time_ms": duration_ms,
        "metrics": {
            "total_pixels": coverage.total_pixels,
            "vegetation_pixels": coverage.vegetation_pixels,
            "coverage_percentage": round6(coverage.coverage_percentage),
            "vegetation_area_sqm": areas.0.map(round6),
            "total_area_sqm": areas.1.map(round6),
            "classification": classification,
            "gsd_m": gsd_m.map(round6),
            "grid_cells": active_grid_cells,
            "plots_analyzed": plots.len(),
            "average_plot_coverage": comparison.average_coverage.map(round6),
            "highest_plot_id": comparison.highest_plot_id,
            "lowest_plot_id": comparison.lowest_plot_id,
            "mask_source": mask_source,
        },
        "artifacts": Value::Object(artifacts),
        "error": if warnings.is_empty() { Value::Null } else { json!(warnings.join("; ")) },
    }))
}

/// Result JSON for a failed run.
pub fn failure_result(execution_id: &str, duration_ms: u64, error: &str) -> Value {
    json!({
        "execution_id": execution_id,
        "status": "failure",
        "execution_time_ms": duration_ms,
        "metrics": {},
        "artifacts": {},
        "error": error,
    })
}

/// Orchestrator: reads the payload, runs the pipeline, writes the result.
/// Returns the process exit code.
pub async fn run_analysis(input_path: &str, output_path: &str) -> i32 {
    let start = Instant::now();
    let out = Path::new(output_path);

    if !fs::try_exists(input_path).await.unwrap_or(false) {
        let msg = format!("Input payload file not found: {input_path}");
        let _ = write_yaml_file(out, &failure_result("unknown", 0, &msg)).await;
        return 1;
    }

    let payload = fs::read_to_string(input_path)
        .await
        .map_err(|e| PluginError::Io(e.to_string()))
        .and_then(|s| {
            serde_yaml::from_str::<Value>(&s)
                .map_err(|e| PluginError::Value(e.to_string()))
                .and_then(|v| {
                    if v.is_object() {
                        Ok(v)
                    } else {
                        Err(PluginError::Value(
                            "Input YAML payload must be a mapping".into(),
                        ))
                    }
                })
        });

    let outcome = match &payload {
        Ok(p) => analyze(p, out, start).await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };

    match outcome {
        Ok(result) => match write_yaml_file(out, &result).await {
            Ok(()) => {
                println!(
                    "Analysis completed successfully in {}ms",
                    result["execution_time_ms"]
                );
                0
            }
            Err(e) => {
                eprintln!("Analysis failed: {e}");
                1
            }
        },
        Err(msg) => {
            let exec_id = payload
                .as_ref()
                .ok()
                .and_then(|p| p["execution_id"].as_str())
                .unwrap_or("unknown");
            let duration_ms = start.elapsed().as_millis() as u64;
            let _ = write_yaml_file(out, &failure_result(exec_id, duration_ms, &msg)).await;
            eprintln!("Analysis failed: {msg}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolve_mask_empty_params_falls_back_to_auto() {
        let payload = json!({ "target": { "image_path": "non_existent.jpg" } });
        let empty_params = json!({});
        let err = resolve_mask(&payload, &empty_params).await.unwrap_err();
        assert!(err.to_string().contains("Image file not found"));
    }

    #[tokio::test]
    async fn resolve_mask_explicit_file_requires_path() {
        let payload = json!({});
        let file_params = json!({ "mask_source": "file", "mask_path": "" });
        let err = resolve_mask(&payload, &file_params).await.unwrap_err();
        assert!(err
            .to_string()
            .contains("mask_source is 'file' but mask_path is empty"));
    }

    #[tokio::test]
    async fn resolve_mask_file_not_found() {
        let payload = json!({});
        let params = json!({ "mask_source": "file", "mask_path": "non_existent_file.png" });
        let err = resolve_mask(&payload, &params).await.unwrap_err();
        assert!(err
            .to_string()
            .contains("Module 4 vegetation mask file not found"));
    }

    #[tokio::test]
    async fn resolve_mask_auto_rejects_unknown_method() {
        let payload = json!({ "target": { "image_path": "test.jpg" } });
        let params = json!({ "mask_source": "auto", "method": "UNSUPPORTED" });
        let err = resolve_mask(&payload, &params).await.unwrap_err();
        assert!(err.to_string().contains("Unknown method: UNSUPPORTED"));
    }

    #[tokio::test]
    async fn resolve_mask_rejects_invalid_source() {
        let payload = json!({});
        let params = json!({ "mask_source": "invalid_source" });
        let err = resolve_mask(&payload, &params).await.unwrap_err();
        assert!(err
            .to_string()
            .contains("mask_source must be 'file' or 'auto'"));
    }

    #[tokio::test]
    async fn healthcheck_returns_healthy() {
        let info = healthcheck_info().await;
        assert_eq!(info["status"], "healthy");
        assert_eq!(info["runtime"], "rust");
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(name: &str) -> Self {
            let unique = format!(
                "aap_m5_{}_{}_{}",
                name,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn load_manifest_metadata_reads_plugin_yaml_without_manifest_json() {
        assert!(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("plugin.yaml")
                .is_file(),
            "plugin.yaml must exist"
        );
        assert!(
            !Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("manifest.json")
                .exists(),
            "manifest.json must be removed"
        );
        let (id, version) = load_manifest_metadata().await;
        assert_eq!(id, "vegetation-coverage-analytics");
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn run_analysis_reads_yaml_payload_and_writes_yaml_result_with_geojson() {
        let dir = TempDirGuard::new("yaml_ok");
        let img_path = dir.0.join("sample.png");
        let mut rgb = RgbaImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                let px = if x < 2 {
                    image::Rgba([10, 220, 10, 255])
                } else {
                    image::Rgba([100, 100, 100, 255])
                };
                rgb.put_pixel(x, y, px);
            }
        }
        rgb.save(&img_path).unwrap();

        let payload_path = dir.0.join("payload.yaml");
        let result_path = dir.0.join("result.yaml");
        let out_dir = dir.0.join("out");
        let payload = json!({
            "execution_id": "m5-test-1",
            "target": {
                "image_path": img_path.to_string_lossy(),
                "metadata": {
                    "resolution": [4, 4],
                    "gps": { "lat": 0.0, "lon": 0.0 },
                    "relative_altitude": 100.0
                }
            },
            "parameters": {
                "mask_source": "auto",
                "method": "ExG",
                "grid_size": 2,
                "gsd_m": 0.05
            },
            "output_dir": out_dir.to_string_lossy()
        });
        write_yaml_file(&payload_path, &payload).await.unwrap();

        let code = run_analysis(
            payload_path.to_str().unwrap(),
            result_path.to_str().unwrap(),
        )
        .await;
        assert_eq!(code, 0);
        let raw_result = std::fs::read_to_string(&result_path).unwrap();
        assert!(!raw_result.trim_start().starts_with('{'));
        let parsed: Value = serde_yaml::from_str(&raw_result).unwrap();
        assert_eq!(parsed["status"], "success");
        let geo_path = parsed["artifacts"]["coverage_zonation"]["file_path"]
            .as_str()
            .unwrap();
        let geo: Value = serde_json::from_str(&std::fs::read_to_string(geo_path).unwrap()).unwrap();
        assert_eq!(geo["type"], "FeatureCollection");
        let first_props = &geo["features"][0]["properties"];
        assert!(first_props["vegetation_area_sqm"].as_f64().is_some());
        assert!(first_props["total_area_sqm"].as_f64().is_some());
        assert!(parsed["artifacts"]["vegetation_mask"]["file_path"]
            .as_str()
            .is_some());
    }

    #[tokio::test]
    async fn run_analysis_skips_vegetation_mask_in_file_mode_without_aoi() {
        let dir = TempDirGuard::new("file_no_mask_echo");
        let mask_in = dir.0.join("upstream_mask.png");
        let mut luma = image::GrayImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                luma.put_pixel(x, y, image::Luma([if x < 2 { 255 } else { 0 }]));
            }
        }
        luma.save(&mask_in).unwrap();

        let payload_path = dir.0.join("payload.yaml");
        let result_path = dir.0.join("result.yaml");
        let out_dir = dir.0.join("out");
        let payload = json!({
            "execution_id": "m5-file-1",
            "target": {
                "image_path": mask_in.to_string_lossy(),
                "metadata": {
                    "resolution": [4, 4],
                    "gps": { "lat": 0.0, "lon": 0.0 },
                    "gsd_m": 0.05
                }
            },
            "parameters": {
                "mask_source": "file",
                "mask_path": mask_in.to_string_lossy(),
                "grid_size": 2
            },
            "output_dir": out_dir.to_string_lossy()
        });
        write_yaml_file(&payload_path, &payload).await.unwrap();

        let code = run_analysis(
            payload_path.to_str().unwrap(),
            result_path.to_str().unwrap(),
        )
        .await;
        assert_eq!(code, 0);
        let parsed: Value =
            serde_yaml::from_str(&std::fs::read_to_string(&result_path).unwrap()).unwrap();
        assert_eq!(parsed["status"], "success");
        assert!(parsed["artifacts"]["coverage_zonation"]["file_path"]
            .as_str()
            .is_some());
        assert!(parsed["artifacts"].get("vegetation_mask").is_none());
        assert!(!out_dir.join("m5-file-1_vegetation_mask.png").exists());
    }

    #[test]
    fn resolve_grid_size_defaults_to_1_for_aoi_and_4_for_full_photo() {
        assert_eq!(resolve_grid_size(&json!({}), true), 1);
        assert_eq!(resolve_grid_size(&json!({ "grid_size": 0 }), true), 1);
        assert_eq!(resolve_grid_size(&json!({}), false), 4);
        assert_eq!(resolve_grid_size(&json!({ "grid_size": 0 }), false), 4);
        assert_eq!(resolve_grid_size(&json!({ "grid_size": 3 }), true), 3);
        assert_eq!(resolve_grid_size(&json!({ "grid_size": 6 }), false), 6);
    }

    #[tokio::test]
    async fn write_mask_png_makes_pixels_outside_aoi_transparent() {
        let dir = TempDirGuard::new("mask_aoi");
        let mask_path = dir.0.join("mask.png");
        let mask = BinaryMask {
            width: 2,
            height: 1,
            data: vec![1, 1],
        };
        write_mask_png(&mask, Some(&[true, false]), mask_path.to_str().unwrap())
            .await
            .unwrap();
        let rgba = image::open(&mask_path).unwrap().to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0).0, [42, 160, 70, 210]);
        assert_eq!(rgba.get_pixel(1, 0).0, [0, 0, 0, 0]);
    }

    #[tokio::test]
    async fn run_analysis_writes_yaml_failure_on_empty_yaml() {
        let dir = TempDirGuard::new("yaml_err");
        let payload_path = dir.0.join("payload.yaml");
        let result_path = dir.0.join("result.yaml");
        std::fs::write(&payload_path, "").unwrap();

        let code = run_analysis(
            payload_path.to_str().unwrap(),
            result_path.to_str().unwrap(),
        )
        .await;
        assert_eq!(code, 1);
        let raw_result = std::fs::read_to_string(&result_path).unwrap();
        assert!(!raw_result.trim_start().starts_with('{'));
        let parsed: Value = serde_yaml::from_str(&raw_result).unwrap();
        assert_eq!(parsed["status"], "failure");
        assert!(parsed["error"].as_str().is_some_and(|s| !s.is_empty()));
    }
}
