//! The impure shell: files, clock, stdout progress, the Python bridge and exit
//! codes. Everything it computes it gets from the pure modules.

use std::cell::RefCell;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use serde_json::{json, Value};

use crate::analysis::analyze_with_context;
use crate::bridge::{self, BridgeTelemetry};
use crate::detection::{detect_trees, DetectorSettings};
use crate::error::{PluginError, Result};
use crate::imaging::check_jpeg_integrity;
use crate::location::image_bounds;
use crate::model::{Detector, ImageGeoreference};
use crate::output::{execution_result, failure_result, Artifact, ExecutionTimings, PluginOutput};
use crate::overlay::{parse_overlay_style, render_overlay};
use crate::payload::{execution_id_of, parse_payload, RunParameters};
use crate::review::ReviewCorrections;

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
    fs::read_to_string(path)
        .map(|s| s.trim_start_matches('\u{feff}').to_string())
        .map_err(|e| io_error(path, e))
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    }
    fs::write(path, bytes).map_err(|e| io_error(path, e))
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

/// Module 2 progress line on stdout.
fn emit_progress(job_id: &str, percent: usize, stage: &str) {
    let line = json!({"job_id": job_id, "percent": percent, "stage": stage});
    let mut stdout = std::io::stdout().lock();
    // Progress is advisory; a closed stdout must not fail the run.
    let _ = writeln!(stdout, "PROGRESS: {line}").and_then(|()| stdout.flush());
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

/// Absolute checkpoint path, `""` for the released weights.
fn checkpoint(parameters: &RunParameters) -> Result<String> {
    let raw = parameters.model_path.trim();
    if parameters.detector != Detector::DeepForest || raw.is_empty() {
        return Ok(String::new());
    }
    let path = std::path::absolute(raw).map_err(|e| io_error(Path::new(raw), e))?;
    if path.is_file() {
        Ok(path.to_string_lossy().into_owned())
    } else {
        Err(PluginError::InvalidInput(format!(
            "DeepForest checkpoint not found: {}",
            path.display()
        )))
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

fn load_optional_review(parameters: &RunParameters) -> Result<Option<ReviewCorrections>> {
    let raw = parameters.review_corrections_path.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let path = Path::new(raw);
    let text = read_text(path)?;
    serde_json::from_str::<ReviewCorrections>(&text)
        .map(Some)
        .map_err(|e| PluginError::InvalidInput(format!("Invalid review corrections JSON: {e}")))
}

fn execute(root: &Path, payload: &Value, result_path: &Path, started: Instant) -> Result<Value> {
    let mut request = parse_payload(payload)?;
    let id = request.execution_id.as_str();

    let photo_started = Instant::now();
    let photo = read_photo(Path::new(&request.image_path))?;
    let photo_load_ms = photo_started.elapsed().as_secs_f64() * 1000.0;

    // Keep georeference dimensions aligned with EXIF-oriented decoded pixels.
    let (actual_w, actual_h) = photo.dimensions();
    if actual_w > 0 && actual_h > 0 {
        request.georef.width_px = actual_w;
        request.georef.height_px = actual_h;
    }

    let model_path = checkpoint(&request.parameters)?;
    let review_corrections = load_optional_review(&request.parameters)?;
    let style = parse_overlay_style(&read_text(&root.join("config.yaml"))?)?;
    let (_, version) = manifest_metadata(&read_text(&root.join("plugin.yaml"))?);

    emit_progress(id, 25, "detecting_trees");
    let detect_started = Instant::now();
    let settings = DetectorSettings {
        detector: request.parameters.detector,
        iou_threshold: request.parameters.iou_threshold,
        gsd_cm: request.georef.gsd_m * 100.0,
    };

    let telemetry_cell = RefCell::new(BridgeTelemetry::default());
    let clahe_ms_cell = RefCell::new(0.0_f64);
    let after_bridge_cell: RefCell<Option<Instant>> = RefCell::new(None);
    let device_pref = request.parameters.device.as_str();

    let detection = detect_trees(&photo, &request.image_id, settings, |enhanced, views| {
        *clahe_ms_cell.borrow_mut() = detect_started.elapsed().as_secs_f64() * 1000.0;
        let (rows, telemetry) = bridge::predict(
            root,
            &model_path,
            device_pref,
            enhanced,
            views,
            |done, total| {
                emit_progress(id, 25 + 45 * done / total, "detecting_trees");
            },
        )?;
        *telemetry_cell.borrow_mut() = telemetry;
        *after_bridge_cell.borrow_mut() = Some(Instant::now());
        Ok(rows)
    })?;
    let canopy_and_dedup_ms = after_bridge_cell
        .borrow()
        .map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
    let processing_time_s = detect_started.elapsed().as_secs_f64();
    let telemetry = telemetry_cell.into_inner();
    let preprocess_time_ms = photo_load_ms + *clahe_ms_cell.borrow() + telemetry.view_prep_time_ms;

    emit_progress(id, 70, "analyzing_detections");
    let post_started = Instant::now();
    let preliminary_timings = ExecutionTimings {
        preprocess_time_ms,
        model_load_time_ms: telemetry.model_load_time_ms,
        inference_time_ms: telemetry.inference_time_ms,
        postprocess_time_ms: canopy_and_dedup_ms,
        total_time_ms: started.elapsed().as_secs_f64() * 1000.0,
    };
    let mut output = analyze_with_context(
        &request,
        detection,
        &now_utc(),
        &version,
        processing_time_s,
        &telemetry,
        preliminary_timings,
        review_corrections,
    )?;

    emit_progress(id, 85, "rendering_overlay");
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

    let postprocess_time_ms = canopy_and_dedup_ms + post_started.elapsed().as_secs_f64() * 1000.0;
    let total_time_ms = started.elapsed().as_secs_f64() * 1000.0;
    output.metadata.timings = ExecutionTimings {
        preprocess_time_ms,
        model_load_time_ms: telemetry.model_load_time_ms,
        inference_time_ms: telemetry.inference_time_ms,
        postprocess_time_ms,
        total_time_ms,
    };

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

/// Re-renders `detection_overlay.png` from an updated `plugin_output.json`
/// (used after manual review corrections in the GUI without re-running the model).
pub fn render_overlay_from_output(
    root: &Path,
    plugin_output_path: &Path,
    overlay_path: &Path,
) -> ExitCode {
    let result = (|| -> Result<()> {
        let output: PluginOutput = serde_json::from_str(&read_text(plugin_output_path)?)
            .map_err(|e| PluginError::InvalidInput(format!("Invalid plugin_output.json: {e}")))?;
        let source_path = output
            .metadata
            .source_image_path
            .as_deref()
            .ok_or_else(|| {
                PluginError::InvalidInput("Missing metadata.source_image_path".into())
            })?;
        let georef_snap = output
            .metadata
            .georeference
            .ok_or_else(|| PluginError::InvalidInput("Missing metadata.georeference".into()))?;
        let photo = read_photo(Path::new(source_path))?;
        let style = parse_overlay_style(&read_text(&root.join("config.yaml"))?)?;
        let georef = ImageGeoreference {
            center: georef_snap.center,
            gsd_m: georef_snap.gsd_m,
            width_px: georef_snap.width_px,
            height_px: georef_snap.height_px,
            rotation_deg: georef_snap.rotation_deg,
        };
        render_overlay(
            &photo,
            &output.detections,
            &georef,
            None,
            &output.metadata.model_name,
            &style,
        )
        .save(overlay_path)
        .map_err(|e| io_error(overlay_path, e))?;
        Ok(())
    })();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Overlay render failed: {error}");
            ExitCode::FAILURE
        }
    }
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
    emit_progress(&execution_id, 10, "loading_payload");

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
            emit_progress(&execution_id, 100, "complete");
            ExitCode::SUCCESS
        }
        Ok(()) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Cannot write the result file: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--healthcheck`: probes the plugin files and the DeepForest bridge (I/O),
/// then reports the pure [`health_verdict`]. The process fails only when the
/// plugin's own files are broken; a missing DeepForest is reported as
/// `unhealthy` on stdout, because the default `deepforest` detector cannot run.
pub fn healthcheck(root: &Path) -> ExitCode {
    let manifest = read_text(&root.join("plugin.yaml"));
    let config = read_text(&root.join("config.yaml")).and_then(|text| parse_overlay_style(&text));
    let (plugin_id, version) = manifest_metadata(manifest.as_deref().unwrap_or_default());
    let file_problems: Vec<String> = [manifest.err(), config.err()]
        .into_iter()
        .flatten()
        .map(|e| e.to_string())
        .collect();
    let python_bridge = bridge::probe(root);
    let deepforest_ready = python_bridge["deepforest_ready"].as_bool().unwrap_or(false);
    let (status, error) = health_verdict(&file_problems, deepforest_ready);
    let report = json!({
        "status": status,
        "plugin_id": plugin_id,
        "version": version,
        "runtime": "rust",
        "python_bridge": python_bridge,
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
/// Healthy only when the plugin's files are usable and DeepForest can run,
/// since `deepforest` is the default detector; the `stub` detector alone is a
/// pipeline check, not a working plugin.
pub fn health_verdict(
    file_problems: &[String],
    deepforest_ready: bool,
) -> (&'static str, Option<String>) {
    let mut problems = file_problems.to_vec();
    if !deepforest_ready {
        problems.push(
            "DeepForest is not installed, so the default 'deepforest' detector cannot run \
             (only 'stub' works); run pip install -r requirements.txt"
                .to_string(),
        );
    }
    if problems.is_empty() {
        ("healthy", None)
    } else {
        ("unhealthy", Some(problems.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_requires_files_and_deepforest() {
        assert_eq!(health_verdict(&[], true), ("healthy", None));
        let (status, error) = health_verdict(&[], false);
        assert_eq!(status, "unhealthy");
        assert!(error.unwrap().contains("DeepForest is not installed"));
        let (status, error) = health_verdict(&["bad config".to_string()], true);
        assert_eq!(status, "unhealthy");
        assert_eq!(error.as_deref(), Some("bad config"));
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
}
