//! The impure shell: files, clock, stdout progress, the ONNX model and exit
//! codes. Everything it computes it gets from the pure modules.

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use serde_json::{json, Value};

use crate::analysis::analyze;
use crate::assets::{locate_model, ModelFile, ASSETS_ENV};
use crate::deepforest::predict_views;
use crate::detection::{detect_trees, DetectorSettings};
use crate::error::{PluginError, Result};
use crate::imaging::check_jpeg_integrity;
use crate::location::image_bounds;
use crate::onnx::{self, Model};
use crate::output::{execution_result, failure_result, Artifact};
use crate::overlay::{parse_overlay_style, render_overlay};
use crate::payload::{execution_id_of, parse_payload, RunParameters};
use crate::review::{apply_review, parse_review_parameters};

const DEFAULT_PLUGIN_ID: &str = "tree-detection-counting";

/// Folder holding `plugin.yaml`: two levels above `bin/main`, else the
/// working directory (Module 2 starts plugins in their folder).
pub fn plugin_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf));
    beside_exe
        .into_iter()
        .chain([cwd.clone()])
        .find(|dir| dir.join("plugin.yaml").is_file())
        .unwrap_or(cwd)
}

fn io_error(path: &Path, error: impl std::fmt::Display) -> PluginError {
    PluginError::Io(format!("{}: {error}", path.display()))
}

fn read_text(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| io_error(path, e))
}

/// Atomic write: stream to a sibling `.tmp.<pid>` file then rename, cleaning up
/// the temp file on failure so incomplete artifacts are never left behind.
fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp.{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or("out"),
        std::process::id()
    ));
    if let Err(e) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(io_error(path, e));
    }
    if let Err(e) = fs::rename(&tmp, path) {
        // On Windows `rename` can fail if destination exists; remove and retry once.
        let _ = fs::remove_file(path);
        if let Err(e2) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(io_error(path, format!("{e}; {e2}")));
        }
    }
    Ok(())
}

/// JSON for `.json` paths, YAML otherwise.
fn write_document(path: &Path, document: &Value) -> Result<()> {
    let is_json = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let text = if is_json {
        serde_json::to_string_pretty(document).map_err(|e| io_error(path, e))?
    } else {
        serde_yaml::to_string(document).map_err(|e| io_error(path, e))?
    };
    write_bytes(path, text.as_bytes())
}

/// `(id, version)` from `plugin.yaml` text, with defaults for anything missing.
pub fn manifest_metadata(plugin_yaml: &str) -> (String, String) {
    let manifest: Value = serde_yaml::from_str(plugin_yaml).unwrap_or(Value::Null);
    let field = |key: &str, default: &str| {
        manifest["metadata"][key]
            .as_str()
            .unwrap_or(default)
            .to_string()
    };
    (field("id", DEFAULT_PLUGIN_ID), field("version", "0.0.0"))
}

/// `YYYY-MM-DDTHH:MM:SS+00:00` from Unix seconds (proleptic Gregorian calendar).
pub fn utc_timestamp(unix_seconds: u64) -> String {
    let (days, seconds) = ((unix_seconds / 86_400) as i64, unix_seconds % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let (era, day_of_era) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

fn now_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    utc_timestamp(seconds)
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Formats a human-readable stage string so Module 2's UI displays stage,
/// device, elapsed time, and real ETA without modifying Module 2.
fn format_stage(
    stage: &str,
    elapsed_ms: u64,
    eta_seconds: Option<u64>,
    device: Option<&str>,
    detail: Option<&str>,
) -> String {
    [
        Some(stage.to_string()),
        detail.map(String::from),
        device.map(String::from),
        Some(format!("elapsed {}s", elapsed_ms / 1000)),
        eta_seconds.map(|eta| format!("ETA ~{eta}s")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" | ")
}

/// Module 2 progress line on stdout with measured timing and optional ETA/device.
#[allow(clippy::too_many_arguments)]
fn emit_progress_rich(
    job_id: &str,
    percent: usize,
    stage: &str,
    elapsed_ms: u64,
    eta_seconds: Option<u64>,
    device: Option<&str>,
    model_name: Option<&str>,
    detail: Option<&str>,
) {
    let stage_text = format_stage(stage, elapsed_ms, eta_seconds, device, detail);
    let payload: serde_json::Map<String, Value> = [
        Some(("job_id", json!(job_id))),
        Some(("percent", json!(percent))),
        Some(("stage", json!(stage_text))),
        Some(("elapsed_ms", json!(elapsed_ms))),
        eta_seconds.map(|eta| ("eta_seconds", json!(eta))),
        device.map(|dev| ("device", json!(dev))),
        model_name.map(|model| ("model_name", json!(model))),
    ]
    .into_iter()
    .flatten()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let line = Value::Object(payload);
    let mut stdout = std::io::stdout().lock();
    // Progress is advisory; a closed stdout must not fail the run.
    let _ = writeln!(stdout, "PROGRESS: {line}").and_then(|()| stdout.flush());
}

/// Estimate remaining seconds from measured elapsed seconds for `done` of `total` views,
/// plus a small tail for post-processing/overlay. Pure.
pub fn estimate_eta_seconds(done: usize, total: usize, stage_elapsed_s: f64) -> Option<u64> {
    if done == 0 || total == 0 || done > total || stage_elapsed_s <= 0.0 {
        return None;
    }
    let remaining_views = (total - done) as f64;
    let per_view = stage_elapsed_s / done as f64;
    // Add ~10% tail for post-processing and overlay rendering.
    let eta = remaining_views * per_view + (stage_elapsed_s * 0.1).min(5.0);
    Some(eta.ceil().max(0.0) as u64)
}

/// Decode the photo upright (EXIF orientation applied).
fn read_photo(path: &Path) -> Result<RgbImage> {
    if !path.is_file() {
        return Err(io_error(path, "image not found"));
    }
    let bytes = fs::read(path).map_err(|e| io_error(path, e))?;
    check_jpeg_integrity(&bytes).map_err(|e| io_error(path, e))?;
    let mut decoder = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| io_error(path, e))?
        .into_decoder()
        .map_err(|e| io_error(path, format!("cannot read image: {e}")))?;
    let orientation = decoder.orientation().map_err(|e| io_error(path, e))?;
    let mut photo = DynamicImage::from_decoder(decoder)
        .map_err(|e| io_error(path, format!("cannot read image: {e}")))?;
    photo.apply_orientation(orientation);
    Ok(photo.into_rgb8())
}

/// The released DeepForest model: the app's asset folder
/// (`AAP_PLUGIN_ASSETS_DIR`) first, then the plugin folder.
fn released_model(root: &Path) -> ModelFile {
    let assets = std::env::var_os(ASSETS_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .map(|dir| std::path::absolute(&dir).unwrap_or(dir));
    let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    locate_model(assets.as_deref(), Some(&root), Path::is_file)
}

/// The `.onnx` file a `deepforest` run loads: `model_path` (a fine-tuned
/// model exported by `training/export_onnx.py`), else the released model.
fn model_file(root: &Path, parameters: &RunParameters) -> Result<PathBuf> {
    let raw = parameters.model_path.trim();
    if raw.is_empty() {
        let released = released_model(root);
        return if released.found {
            Ok(released.path)
        } else {
            Err(PluginError::Inference(released.missing_message()))
        };
    }
    let path = std::path::absolute(raw).map_err(|e| io_error(Path::new(raw), e))?;
    let is_onnx = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"));
    match (path.is_file(), is_onnx) {
        (true, true) => Ok(path),
        (true, false) => Err(PluginError::InvalidInput(format!(
            "model_path must be an .onnx file; export a DeepForest checkpoint with \
             training/export_onnx.py first: {}",
            path.display()
        ))),
        (false, _) => Err(PluginError::InvalidInput(format!(
            "DeepForest model not found: {}",
            path.display()
        ))),
    }
}

/// The payload's `output_dir`, or the result file's folder for an empty or
/// placeholder (`/absolute/...`) value, or when it cannot be created.
fn resolve_output_dir(requested: &str, result_path: &Path) -> PathBuf {
    let fallback = || {
        std::path::absolute(result_path)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    };
    if requested.is_empty() || requested.starts_with("/absolute/") {
        return fallback();
    }
    match fs::create_dir_all(requested).and_then(|()| std::path::absolute(requested)) {
        Ok(dir) => dir,
        Err(_) => fallback(),
    }
}

fn execute(root: &Path, payload: &Value, result_path: &Path, started: Instant) -> Result<Value> {
    let request = parse_payload(payload)?;
    let id = request.execution_id.as_str();
    let photo = read_photo(Path::new(&request.image_path))?;
    let style = parse_overlay_style(&read_text(&root.join("config.yaml"))?)?;
    let (_, version) = manifest_metadata(&read_text(&root.join("plugin.yaml"))?);

    let model_name = request.parameters.detector.name();
    emit_progress_rich(
        id,
        20,
        "initializing_model",
        elapsed_ms(started),
        None,
        None,
        Some(model_name),
        Some("Loading model and preparing contrast-enhanced image"),
    );
    let detect_started = Instant::now();
    let settings = DetectorSettings {
        detector: request.parameters.detector,
        iou_threshold: request.parameters.iou_threshold,
        gsd_cm: request.georef.gsd_m * 100.0,
    };
    let mut active_device: &'static str = "cpu";
    let mut extra_warnings: Vec<String> = Vec::new();
    let raw_detection = detect_trees(&photo, &request.image_id, settings, |enhanced, views| {
        let mut model = Model::load(
            &model_file(root, &request.parameters)?,
            request.parameters.device,
        )?;
        active_device = model.device();
        if let Some(reason) = model.fallback_reason() {
            extra_warnings.push(reason.to_string());
        }
        let infer_started = Instant::now();
        emit_progress_rich(
            id,
            25,
            "detecting_trees",
            elapsed_ms(started),
            None,
            Some(active_device),
            Some(model_name),
            Some(&format!("0/{} views", views.len())),
        );
        predict_views(
            enhanced,
            views,
            |chw, width, height| model.detect(chw, width, height),
            |done, total| {
                let eta = estimate_eta_seconds(done, total, infer_started.elapsed().as_secs_f64());
                emit_progress_rich(
                    id,
                    25 + 45 * done / total,
                    "detecting_trees",
                    elapsed_ms(started),
                    eta,
                    Some(active_device),
                    Some(model_name),
                    Some(&format!("view {done}/{total}")),
                );
            },
        )
    })?;
    let processing_time_s = detect_started.elapsed().as_secs_f64();

    // Feature 7 (Detection Review): apply user-supplied removals & manual additions.
    let (detection, review_counts) = match parse_review_parameters(
        &request.parameters.review_remove_ids,
        &request.parameters.review_add_boxes,
    )? {
        Some(corrections) => {
            let reviewed = apply_review(raw_detection.detections, corrections);
            let counts = (reviewed.removed_ids.len(), reviewed.added_count);
            (
                crate::detection::DetectionOutput {
                    detections: reviewed.final_detections,
                    ..raw_detection
                },
                counts,
            )
        }
        None => (raw_detection, (0, 0)),
    };

    emit_progress_rich(
        id,
        75,
        "analyzing_detections",
        elapsed_ms(started),
        Some(2),
        Some(active_device),
        Some(model_name),
        Some("count, density & coordinates"),
    );
    let output = analyze(
        &request,
        detection,
        &now_utc(),
        &version,
        processing_time_s,
        active_device,
        &extra_warnings,
        review_counts,
    )?;

    emit_progress_rich(
        id,
        88,
        "rendering_overlay",
        elapsed_ms(started),
        Some(1),
        Some(active_device),
        Some(model_name),
        Some("Rendering annotated overlay and GeoJSON artifacts"),
    );
    let output_dir = resolve_output_dir(&request.output_dir, result_path);
    let artifact_path = |suffix: &str| output_dir.join(format!("{id}_{suffix}"));
    let artifacts = [
        Artifact {
            key: "detection_overlay",
            file_path: artifact_path("detection_overlay.png")
                .to_string_lossy()
                .into_owned(),
            format: "image/png",
            bounds: Some(image_bounds(&request.georef)),
        },
        Artifact {
            key: "tree_points",
            file_path: artifact_path("tree_points.geojson")
                .to_string_lossy()
                .into_owned(),
            format: "application/geo+json",
            bounds: None,
        },
        Artifact {
            key: "plugin_output",
            file_path: artifact_path("plugin_output.json")
                .to_string_lossy()
                .into_owned(),
            format: "application/json",
            bounds: None,
        },
    ];
    let [overlay_path, points_path, output_path] =
        artifacts.each_ref().map(|a| PathBuf::from(&a.file_path));

    render_overlay(
        &photo,
        &output.detections,
        &request.georef,
        request.aoi.as_deref(),
        &output.metadata.model_name,
        &style,
    )
    .save(&overlay_path)
    .map_err(|e| io_error(&overlay_path, e))?;
    write_bytes(&points_path, output.geojson.as_bytes())?;
    write_document(
        &output_path,
        &serde_json::to_value(&output).map_err(|e| io_error(&output_path, e))?,
    )?;

    Ok(execution_result(
        &output,
        id,
        elapsed_ms(started),
        &artifacts,
    ))
}

/// `--input <payload> --output <result>`: always writes a result file; a
/// failure becomes `status: failure` and exit code 1.
pub fn run(root: &Path, input: &Path, output: &Path) -> ExitCode {
    let started = Instant::now();
    let payload = read_text(input).and_then(|text| {
        serde_yaml::from_str::<Value>(&text)
            .map_err(|e| PluginError::InvalidInput(format!("payload is not YAML: {e}")))
    });
    let execution_id = payload
        .as_ref()
        .map_or_else(|_| "unknown".to_string(), execution_id_of);
    emit_progress_rich(
        &execution_id,
        10,
        "loading_payload",
        elapsed_ms(started),
        None,
        None,
        None,
        Some("Validating payload and image"),
    );

    let (document, succeeded) = match payload.and_then(|p| execute(root, &p, output, started)) {
        Ok(result) => (result, true),
        Err(error) => {
            eprintln!("Analysis failed: {error}");
            (
                failure_result(&execution_id, elapsed_ms(started), &error.to_string()),
                false,
            )
        }
    };
    match write_document(output, &document) {
        Ok(()) if succeeded => {
            emit_progress_rich(
                &execution_id,
                100,
                "complete",
                elapsed_ms(started),
                Some(0),
                document["metrics"]["device"].as_str(),
                document["metrics"]["model_name"].as_str(),
                Some("Analysis complete"),
            );
            ExitCode::SUCCESS
        }
        Ok(()) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Cannot write the result file: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--healthcheck`: probes the plugin files, the ONNX build and the model
/// file (I/O), then reports the pure [`health_verdict`]. The process fails
/// only when the plugin's own files are broken; a missing model or ONNX
/// Runtime is reported as `unhealthy` on stdout, because the default
/// `deepforest` detector cannot run.
pub fn healthcheck(root: &Path) -> ExitCode {
    let manifest = read_text(&root.join("plugin.yaml"));
    let config = read_text(&root.join("config.yaml")).and_then(|text| parse_overlay_style(&text));
    let (plugin_id, version) = manifest_metadata(manifest.as_deref().unwrap_or_default());
    let file_problems: Vec<String> = [manifest.err(), config.err()]
        .into_iter()
        .flatten()
        .map(|e| e.to_string())
        .collect();
    let model = released_model(root);
    let (status, error) = health_verdict(&file_problems, onnx::COMPILED, &model);
    let report = json!({
        "status": status,
        "plugin_id": plugin_id,
        "version": version,
        "runtime": "rust",
        "onnx_runtime_enabled": onnx::COMPILED,
        "gpu_provider_enabled": onnx::GPU_COMPILED,
        "model_path": model.path.display().to_string(),
        "model_found": model.found,
        "error": error,
    });
    let text = serde_yaml::to_string(&report).unwrap_or_else(|_| report.to_string());
    if file_problems.is_empty() {
        print!("{text}");
        ExitCode::SUCCESS
    } else {
        eprint!("{text}");
        ExitCode::FAILURE
    }
}

/// Health verdict from what the probe found. Pure.
///
/// Healthy only when the plugin's files are usable and DeepForest can run
/// (built with the `onnx` feature, model downloaded), since `deepforest` is
/// the default detector; the `stub` detector alone is a pipeline check, not a
/// working plugin.
pub fn health_verdict(
    file_problems: &[String],
    onnx_compiled: bool,
    model: &ModelFile,
) -> (&'static str, Option<String>) {
    let problems: Vec<String> = file_problems
        .iter()
        .cloned()
        .chain((!onnx_compiled).then(|| onnx::NOT_COMPILED.to_string()))
        .chain((!model.found).then(|| model.missing_message()))
        .collect();
    if problems.is_empty() {
        ("healthy", None)
    } else {
        ("unhealthy", Some(problems.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Detector;

    fn model(found: bool) -> ModelFile {
        ModelFile {
            path: PathBuf::from("/assets/models/deepforest-tree.onnx"),
            found,
        }
    }

    #[test]
    fn health_requires_files_onnx_and_the_model() {
        assert_eq!(health_verdict(&[], true, &model(true)), ("healthy", None));
        let (status, error) = health_verdict(&[], false, &model(true));
        assert_eq!(status, "unhealthy");
        assert!(error.unwrap().contains("'onnx' feature"));
        let (status, error) = health_verdict(&["bad config".to_string()], true, &model(true));
        assert_eq!(status, "unhealthy");
        assert_eq!(error.as_deref(), Some("bad config"));
        let (status, error) = health_verdict(&[], true, &model(false));
        assert_eq!(status, "unhealthy");
        let error = error.unwrap();
        assert!(error.contains("deepforest-tree.onnx") && error.contains("Plugin Manager"));
    }

    #[test]
    fn plugin_yaml_declares_the_model_as_an_asset() {
        let manifest = read_yaml(&root().join("plugin.yaml"));
        let declared: Vec<&str> = manifest["assets"]
            .as_array()
            .expect("plugin.yaml lists the model under assets:")
            .iter()
            .filter_map(|asset| asset["path"].as_str())
            .collect();
        assert_eq!(declared, [crate::assets::MODEL]);
    }

    #[test]
    fn timestamps_follow_the_gregorian_calendar() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00+00:00");
        assert_eq!(utc_timestamp(1_700_000_000), "2023-11-14T22:13:20+00:00");
    }

    #[test]
    fn manifest_metadata_reads_plugin_yaml() {
        let text = read_text(&Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.yaml")).unwrap();
        let (id, version) = manifest_metadata(&text);
        assert_eq!(id, "tree-detection-counting");
        assert_eq!(
            version,
            env!("CARGO_PKG_VERSION"),
            "plugin.yaml and Cargo.toml versions must match"
        );
        assert_eq!(
            manifest_metadata("not: [valid"),
            (DEFAULT_PLUGIN_ID.to_string(), "0.0.0".to_string())
        );
    }

    #[test]
    fn plugin_yaml_offers_exactly_the_detectors_the_code_knows() {
        let manifest = read_yaml(&root().join("plugin.yaml"));
        let detector = manifest["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "detector")
            .unwrap();
        let offered: Vec<&str> = detector["options"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(offered, Detector::ALL.map(Detector::name));
        assert_eq!(detector["default"], Detector::default().name());
    }

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    fn read_yaml(path: &Path) -> Value {
        serde_yaml::from_str(&read_text(path).unwrap()).unwrap()
    }

    #[test]
    fn stub_run_writes_a_warning_result_and_all_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("DJI_0042.png");
        RgbImage::from_pixel(64, 48, image::Rgb([60, 140, 60]))
            .save(&image)
            .unwrap();
        let payload = json!({
            "execution_id": "exec_e2e",
            "output_dir": dir.path().join("runs").to_string_lossy(),
            "target": {
                "image_path": image.to_string_lossy(),
                "metadata": {"resolution": [64, 48], "gps": {"lat": -1.2445, "lon": 116.8535}, "gsd_m": 0.05}
            },
            "parameters": {"detector": "stub"}
        });
        let (input, output) = (
            dir.path().join("payload.yaml"),
            dir.path().join("result.yaml"),
        );
        write_document(&input, &payload).unwrap();

        assert_eq!(run(root(), &input, &output), ExitCode::SUCCESS);
        let result = read_yaml(&output);
        assert_eq!(result["status"], "warning");
        assert_eq!(result["metrics"]["tree_count"], 0);
        assert_eq!(
            result["artifacts"]["detection_overlay"]["bounds"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        for key in ["detection_overlay", "tree_points", "plugin_output"] {
            let path = result["artifacts"][key]["file_path"].as_str().unwrap();
            assert!(Path::new(path).is_file(), "{key} was not written");
        }
    }

    #[test]
    fn corrupt_payload_writes_a_failure_result() {
        let dir = tempfile::tempdir().unwrap();
        let (input, output) = (dir.path().join("bad.yaml"), dir.path().join("result.yaml"));
        fs::write(&input, "- not\n- a\n- mapping\n").unwrap();

        assert_eq!(run(root(), &input, &output), ExitCode::FAILURE);
        let result = read_yaml(&output);
        assert_eq!(result["status"], "failure");
        assert_eq!(result["execution_id"], "unknown");
        assert!(result["error"].as_str().is_some_and(|e| !e.is_empty()));
    }

    #[test]
    fn missing_image_is_a_failure_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let payload = json!({
            "execution_id": "exec_missing",
            "target": {
                "image_path": dir.path().join("nope.jpg").to_string_lossy(),
                "metadata": {"resolution": [10, 10], "gps": {"lat": 0, "lon": 0}}
            },
            "parameters": {}
        });
        let (input, output) = (
            dir.path().join("payload.yaml"),
            dir.path().join("result.yaml"),
        );
        write_document(&input, &payload).unwrap();

        assert_eq!(run(root(), &input, &output), ExitCode::FAILURE);
        let error = read_yaml(&output)["error"].as_str().unwrap().to_string();
        assert!(error.contains("image not found"), "{error}");
    }

    #[test]
    fn truncated_jpeg_is_rejected_before_detection() {
        let dir = tempfile::tempdir().unwrap();
        let img = RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 5) as u8, 140, (y * 3) as u8])
        });
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
            .encode_image(&img)
            .unwrap();
        let image_path = dir.path().join("truncated.jpg");
        fs::write(&image_path, &bytes[..bytes.len() / 2]).unwrap();

        let payload = json!({
            "execution_id": "exec_trunc",
            "output_dir": dir.path().join("runs").to_string_lossy(),
            "target": {
                "image_path": image_path.to_string_lossy(),
                "metadata": {"resolution": [64, 48], "gps": {"lat": -1.2445, "lon": 116.8535}, "gsd_m": 0.05}
            },
            "parameters": {"detector": "stub"}
        });
        let (input, output) = (
            dir.path().join("payload.yaml"),
            dir.path().join("result.yaml"),
        );
        write_document(&input, &payload).unwrap();

        assert_eq!(run(root(), &input, &output), ExitCode::FAILURE);
        let result = read_yaml(&output);
        assert_eq!(result["status"], "failure");
        let error = result["error"].as_str().unwrap();
        assert!(error.contains("end-of-image"), "{error}");
    }

    #[test]
    fn placeholder_output_dir_falls_back_to_the_result_folder() {
        let dir = tempfile::tempdir().unwrap();
        let result = dir.path().join("result.yaml");
        assert_eq!(
            resolve_output_dir("/absolute/path/to/runs", &result),
            dir.path()
        );
        assert_eq!(resolve_output_dir("", &result), dir.path());
    }

    #[test]
    fn eta_reflects_measured_view_rate() {
        assert_eq!(estimate_eta_seconds(0, 10, 5.0), None);
        assert_eq!(estimate_eta_seconds(5, 10, 10.0), Some(11));
        assert_eq!(estimate_eta_seconds(10, 10, 20.0), Some(2));
    }
}
