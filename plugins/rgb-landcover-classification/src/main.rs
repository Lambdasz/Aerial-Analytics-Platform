//! Imperative Shell for Module 8 (CLI, YAML/JSON I/O, image loading, PROGRESS emission).

use rgb_landcover_classification::geo::{
    rasterize_geometry_mask, resolve_wgs84_georeference, GeoReference,
};
use rgb_landcover_classification::health::{health_report, manifest_metadata, HealthProbe};
use rgb_landcover_classification::inference::run_tiled_onnx_inference;
use rgb_landcover_classification::params::validate_parameters;
use rgb_landcover_classification::paths::resolve_from_env;
use rgb_landcover_classification::pipeline::run_functional_core;
use rgb_landcover_classification::plots::{
    analyze_plots, build_grid_plots, parse_plots, PlotAnalysisReport,
};
use rgb_landcover_classification::scale::{resolve_gsd, ScaleMetadata};
use rgb_landcover_classification::types::{
    format_unix_timestamp, ArtifactRef, Backbone, ClassSpec, PluginError, PluginResult,
    PreprocessingSpec,
};
use rgb_landcover_classification::vector::{build_boundary_geojson, georeference_boundary};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn load_preprocessing_sidecar(model_path: &Path) -> Option<PreprocessingSpec> {
    let sidecar = model_path.with_extension("onnx.json");
    let text = fs::read_to_string(sidecar).ok()?;
    let doc: Value = serde_json::from_str(&text).ok()?;
    let prep = doc.get("preprocessing")?;
    serde_json::from_value(prep.clone()).ok()
}

fn report_progress(job_id: &str, percent: u8, stage: &str) {
    let line = json!({
        "job_id": job_id,
        "percent": percent.min(100),
        "stage": stage,
    });
    println!("PROGRESS:{line}");
}

fn write_result_yaml(path: &Path, result: &PluginResult) -> Result<(), PluginError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| PluginError::Io(e.to_string()))?;
    }
    let text = serde_yaml::to_string(result).map_err(|e| PluginError::Io(e.to_string()))?;
    fs::write(path, text).map_err(|e| PluginError::Io(e.to_string()))
}

fn write_failure(path: &Path, execution_id: &str, message: &str) -> ExitCode {
    let fail = PluginResult {
        execution_id: execution_id.to_string(),
        status: "failure".into(),
        execution_time_ms: 0,
        metrics: BTreeMap::new(),
        artifacts: BTreeMap::new(),
        error: Some(message.to_string()),
    };
    let _ = write_result_yaml(path, &fail);
    eprintln!("{message}");
    ExitCode::from(1)
}

#[allow(clippy::too_many_arguments)]
fn write_boundary_artifact(
    out_dir: &Path,
    georef: &GeoReference,
    labels: &[u8],
    classes: &[ClassSpec],
    analysis_mask: &[bool],
    width: usize,
    height: usize,
    gsd_m_per_px: Option<f64>,
) -> Option<(String, ArtifactRef)> {
    let pixel_boundary =
        build_boundary_geojson(labels, classes, analysis_mask, width, height, gsd_m_per_px);
    let geo_boundary = georeference_boundary(&pixel_boundary, georef, width, height).ok()?;
    let boundary_path = out_dir.join("boundary.geojson");
    let text = serde_json::to_string_pretty(&geo_boundary).ok()?;
    fs::write(&boundary_path, text).ok()?;
    Some((
        "boundary_vector".to_string(),
        ArtifactRef {
            file_path: boundary_path.to_string_lossy().into_owned(),
            format: "application/geo+json".into(),
            bounds: None,
        },
    ))
}

fn write_plot_artifact(
    out_dir: &Path,
    report: &PlotAnalysisReport,
) -> Option<(String, ArtifactRef)> {
    let plot_path = out_dir.join("plot_analysis.json");
    let text = serde_json::to_string_pretty(report).ok()?;
    fs::write(&plot_path, text).ok()?;
    Some((
        "plot_analysis".to_string(),
        ArtifactRef {
            file_path: plot_path.to_string_lossy().into_owned(),
            format: "application/json".into(),
            bounds: None,
        },
    ))
}

/// Plugin id and version read from the `plugin.yaml` in the plugin folder, so
/// the report carries the version the manifest declares. I/O.
fn manifest_identity() -> (String, String) {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let beside_exe = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf));
    beside_exe
        .into_iter()
        .chain([cwd])
        .find_map(|dir| fs::read_to_string(dir.join("plugin.yaml")).ok())
        .map_or_else(
            || {
                (
                    "rgb-landcover-classification".to_string(),
                    env!("CARGO_PKG_VERSION").to_string(),
                )
            },
            |text| manifest_metadata(&text),
        )
}

/// Probes the runtime (I/O) and prints the pure [`health_report`].
fn handle_healthcheck() -> ExitCode {
    let resolved = resolve_from_env(Path::new(Backbone::Resnet101.default_onnx_path()));
    let probe = HealthProbe {
        onnx_compiled: cfg!(feature = "onnx"),
        weights_found: resolved.is_file(),
        weights_path: resolved.display().to_string(),
    };
    let (plugin_id, version) = manifest_identity();
    // Exit 0 either way: the report itself carries the status, and the core
    // reads `status`/`error` from stdout.
    println!("{}", health_report(&plugin_id, &version, &probe));
    ExitCode::SUCCESS
}

fn run_execution(input_path: &Path, output_path: &Path) -> ExitCode {
    let started = Instant::now();
    let raw_text = match fs::read_to_string(input_path) {
        Ok(t) => t,
        Err(e) => return write_failure(output_path, "unknown", &format!("Io: {e}")),
    };
    let payload: Value = match serde_yaml::from_str(raw_text.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => return write_failure(output_path, "unknown", &format!("Invalid payload YAML: {e}")),
    };

    let execution_id = payload
        .get("execution_id")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();

    report_progress(&execution_id, 5, "validating_input");

    let params = match validate_parameters(payload.get("parameters").unwrap_or(&json!({}))) {
        Ok(p) => p,
        Err(e) => return write_failure(output_path, &execution_id, &e.to_string()),
    };

    let target = match payload.get("target") {
        Some(t) => t,
        None => return write_failure(output_path, &execution_id, "Missing target in payload"),
    };
    if let Some(mime) = target.get("mime_type").and_then(Value::as_str) {
        if !matches!(mime, "image/jpeg" | "image/png" | "image/tiff") {
            return write_failure(
                output_path,
                &execution_id,
                &PluginError::UnsupportedMimeType(format!("unsupported mime_type: {mime}"))
                    .to_string(),
            );
        }
    }

    let image_path = PathBuf::from(
        target
            .get("image_path")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    if !image_path.is_file() {
        return write_failure(
            output_path,
            &execution_id,
            &format!("Image not found: {}", image_path.display()),
        );
    }

    report_progress(&execution_id, 15, "loading_image");
    let dyn_img = match image::open(&image_path) {
        Ok(img) => img,
        Err(e) => return write_failure(output_path, &execution_id, &format!("Image load error: {e}")),
    };
    let valid_alpha_mask: Option<Vec<bool>> = if dyn_img.color().has_alpha() {
        let rgba = dyn_img.to_rgba8();
        Some(rgba.pixels().map(|p| p[3] > 0).collect())
    } else {
        None
    };
    let rgb_img = dyn_img.to_rgb8();
    let (width, height) = (rgb_img.width() as usize, rgb_img.height() as usize);
    let rgb_bytes = rgb_img.into_raw();

    report_progress(&execution_id, 35, "running_onnx_inference");
    let raw_model_path = resolve_from_env(Path::new(&params.weights_path));
    let model_path = if raw_model_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pt"))
    {
        let onnx_sibling = raw_model_path.with_extension("onnx");
        if onnx_sibling.is_file() {
            onnx_sibling
        } else {
            return write_failure(
                output_path,
                &execution_id,
                &format!(
                    "MissingModel: Rust runtime requires .onnx weights (got '{}'). Run export_onnx.py first.",
                    raw_model_path.display()
                ),
            );
        }
    } else {
        raw_model_path
    };
    let prep = load_preprocessing_sidecar(&model_path).unwrap_or_default();
    let (probs_chw, tiles_processed) = match run_tiled_onnx_inference(
        &model_path,
        &rgb_bytes,
        width,
        height,
        params.tile_size,
        params.tile_overlap,
        params.classes.len(),
        &prep,
    ) {
        Ok(res) => res,
        Err(e) => return write_failure(output_path, &execution_id, &e.to_string()),
    };

    report_progress(&execution_id, 75, "functional_postprocessing");
    let metadata = target.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let pre_scale_meta = ScaleMetadata {
        width,
        height,
        wgs84_bounds: params.image_bounds,
        // Height above ground first; sea-level altitude only as a fallback.
        altitude_m: metadata
            .get("relative_altitude")
            .and_then(Value::as_f64)
            .or_else(|| metadata.get("altitude").and_then(Value::as_f64)),
        sensor_width_mm: metadata.get("sensor_width_mm").and_then(Value::as_f64),
        focal_length_mm: metadata.get("focal_length_mm").and_then(Value::as_f64),
        app_gsd_m: metadata.get("gsd_m").and_then(Value::as_f64),
    };
    let pre_scale = resolve_gsd(params.gsd_m_per_px, &pre_scale_meta);
    let georef = resolve_wgs84_georeference(
        &metadata,
        params.image_bounds,
        pre_scale.gsd_m_per_px,
        params.gsd_m_per_px > 0.0,
        width,
        height,
    );
    let scale_meta = ScaleMetadata {
        wgs84_bounds: georef.as_ref().map(|g| g.bounds),
        ..pre_scale_meta
    };

    let aoi_mask = match payload.get("aoi") {
        Some(aoi) if !aoi.is_null() => {
            match rasterize_geometry_mask(aoi, width, height, georef.as_ref()) {
                Ok(m) => m,
                Err(e) => return write_failure(output_path, &execution_id, &e.to_string()),
            }
        }
        _ => vec![true; width * height],
    };
    let analysis_mask: Vec<bool> = match valid_alpha_mask {
        Some(alpha) => aoi_mask
            .into_iter()
            .zip(alpha)
            .map(|(a, v)| a && v)
            .collect(),
        None => aoi_mask,
    };

    let core_out = run_functional_core(
        &probs_chw,
        &rgb_bytes,
        &analysis_mask,
        width,
        height,
        &params,
        &scale_meta,
    );

    report_progress(&execution_id, 85, "analyzing_plots");
    let parsed_plots = match parse_plots(&params.plots_json) {
        Ok(p) => p,
        Err(e) => return write_failure(output_path, &execution_id, &e.to_string()),
    };
    let plots = if parsed_plots.is_empty() && params.grid_rows > 0 && params.grid_cols > 0 {
        build_grid_plots(
            width,
            height,
            params.grid_rows,
            params.grid_cols,
            georef.as_ref(),
        )
    } else {
        parsed_plots
    };

    let plot_report = if !plots.is_empty() {
        match analyze_plots(
            &core_out.labels,
            &core_out.confidences,
            &analysis_mask,
            &plots,
            &params.classes,
            core_out.scale.gsd_m_per_px,
            width,
            height,
            georef.as_ref(),
        ) {
            Ok(rep) => Some(rep),
            Err(e) => return write_failure(output_path, &execution_id, &e.to_string()),
        }
    } else {
        None
    };

    report_progress(&execution_id, 92, "writing_artifacts");
    let out_dir = payload
        .get("output_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| output_path.parent().unwrap_or(Path::new(".")).to_path_buf());
    if let Err(e) = fs::create_dir_all(&out_dir) {
        return write_failure(output_path, &execution_id, &format!("Io: {e}"));
    }

    let mask_path = out_dir.join("mask.png");
    if let Err(e) = image::save_buffer(
        &mask_path,
        &core_out.rgba_mask,
        width as u32,
        height as u32,
        image::ColorType::Rgba8,
    ) {
        return write_failure(output_path, &execution_id, &format!("Mask write error: {e}"));
    }

    let mask_entry = (
        "mask_raster".to_string(),
        ArtifactRef {
            file_path: mask_path.to_string_lossy().into_owned(),
            format: "image/png".into(),
            bounds: georef.as_ref().map(|g| g.bounds),
        },
    );

    let boundary_entry = georef.as_ref().and_then(|g| {
        write_boundary_artifact(
            &out_dir,
            g,
            &core_out.labels,
            &params.classes,
            &analysis_mask,
            width,
            height,
            core_out.scale.gsd_m_per_px,
        )
    });

    let plot_entry = plot_report
        .as_ref()
        .and_then(|rep| write_plot_artifact(&out_dir, rep));

    let executed_epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let executed_at = format_unix_timestamp(executed_epoch_secs, params.timezone);

    let stats_path = out_dir.join("class_statistics.json");
    let stats_doc = json!({
        "backbone": params.backbone.as_str(),
        "model_family": "DeepLabV3+",
        "runtime": "rust-functional-core",
        "timezone": params.timezone.as_str(),
        "timezone_label": params.timezone.label(),
        "executed_at": executed_at,
        "tiles_processed": tiles_processed,
        "scale": core_out.scale,
        "classes": core_out.class_statistics,
        "metrics": core_out.metrics,
        "plot_analysis": plot_report,
    });
    if let Err(e) = fs::write(
        &stats_path,
        serde_json::to_string_pretty(&stats_doc).unwrap_or_default(),
    ) {
        return write_failure(output_path, &execution_id, &format!("Stats write error: {e}"));
    }
    let stats_entry = (
        "class_statistics".to_string(),
        ArtifactRef {
            file_path: stats_path.to_string_lossy().into_owned(),
            format: "application/json".into(),
            bounds: None,
        },
    );

    let artifacts: BTreeMap<String, ArtifactRef> = [
        Some(mask_entry),
        boundary_entry,
        plot_entry,
        Some(stats_entry),
    ]
    .into_iter()
    .flatten()
    .collect();

    let result = PluginResult {
        execution_id: execution_id.clone(),
        status: "success".into(),
        execution_time_ms: started.elapsed().as_millis() as u64,
        metrics: core_out.metrics,
        artifacts,
        error: None,
    };

    report_progress(&execution_id, 100, "writing_output");
    if let Err(e) = write_result_yaml(output_path, &result) {
        return write_failure(output_path, &execution_id, &e.to_string());
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--healthcheck") {
        return handle_healthcheck();
    }
    if let Some(pos) = args.iter().position(|a| a == "--validate-parameters") {
        let raw = args.get(pos + 1).map(String::as_str).unwrap_or("");
        return match serde_yaml::from_str::<Value>(raw)
            .map_err(|e| PluginError::InvalidParameter(e.to_string()))
            .and_then(|v| validate_parameters(&v))
        {
            Ok(_) => {
                println!("valid");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(2)
            }
        };
    }

    let input = args
        .iter()
        .position(|a| a == "--input")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let output = args
        .iter()
        .position(|a| a == "--output")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    match (input, output) {
        (Some(inp), Some(out)) => run_execution(&inp, &out),
        _ => {
            eprintln!("Usage: rgb-landcover-classification --healthcheck | --validate-parameters <yaml> | --input <payload.yaml> --output <result.yaml>");
            ExitCode::from(2)
        }
    }
}
