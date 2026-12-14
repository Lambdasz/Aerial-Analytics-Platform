//! Alur CLI dari file payload sampai YAML hasil dan artefak PNG.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use serde_json::{json, Value};

use crate::domain::analysis::{
    analyze_green_pixels, count_green_pixels, detect_vegetation, restrict_mask, select_pixels,
    visualize_detection,
};
use crate::domain::models::{AnalysisError, Result};
use crate::io::image_io::{generate_mask_artifact, load_image, save_rgb_artifact};
use crate::payload::AnalysisRequest;

/// Membaca payload, menjalankan pipeline, dan mengembalikan exit code proses.
pub fn run_analysis(input_path: &str, output_path: &str) -> i32 {
    let start = Instant::now();
    let output = Path::new(output_path);

    if !Path::new(input_path).exists() {
        let message = format!("Input payload file not found: {input_path}");
        let _ = write_yaml(output, &failure_result("unknown", 0, &message));
        return 1;
    }

    let payload = read_payload(input_path);
    let outcome = payload
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|payload| {
            analyze(AnalysisRequest::from_payload(payload), output, start)
                .map_err(|error| error.to_string())
        });

    match outcome {
        Ok(result) => match write_yaml(output, &result) {
            Ok(()) => {
                println!(
                    "Analysis completed successfully in {}ms",
                    result["execution_time_ms"]
                );
                0
            }
            Err(error) => {
                eprintln!("Analysis failed: {error}");
                1
            }
        },
        Err(message) => {
            let id = payload
                .as_ref()
                .ok()
                .and_then(|payload| payload["execution_id"].as_str())
                .unwrap_or("unknown");
            let _ = write_yaml(output, &failure_result(id, elapsed_ms(start), &message));
            eprintln!("Analysis failed: {message}");
            1
        }
    }
}

fn analyze(request: AnalysisRequest<'_>, output: &Path, start: Instant) -> Result<Value> {
    let id = request.execution_id;
    let output_dir = resolve_output_dir(request.output_dir, output)?;
    request.validate_parameters()?;
    let threshold = request.threshold()?;
    let rgb = load_image(request.image_path)?;
    let bounds = request.bounds(rgb.width, rgb.height);
    let keep = request.aoi_mask(bounds.as_deref(), rgb.width, rgb.height);
    let keep = keep.as_deref();
    let detected = detect_vegetation(&rgb, request.method, threshold)?;
    let mask = match keep {
        Some(keep) => restrict_mask(detected, keep),
        None => detected,
    };

    let green_coverage = count_green_pixels(&mask);
    let stats = match keep {
        Some(keep) => analyze_green_pixels(&select_pixels(&rgb, keep)),
        None => analyze_green_pixels(&rgb),
    };
    let mask_path = output_dir.join(format!("{id}_vegetation_mask.png"));
    let mask_path = generate_mask_artifact(
        &mask,
        rgb.width,
        rgb.height,
        keep,
        &mask_path.to_string_lossy(),
    )?;
    let overlay_path = output_dir.join(format!("{id}_overlay.png"));
    let overlay_path = save_rgb_artifact(
        visualize_detection(&rgb, &mask)?,
        rgb.width,
        rgb.height,
        keep,
        &overlay_path.to_string_lossy(),
    )?;
    let duration_ms = elapsed_ms(start);

    Ok(json!({
        "execution_id": id,
        "status": "success",
        "execution_time_ms": duration_ms,
        "metrics": {
            "green_coverage": green_coverage,
            "mean_green": stats.mean_green,
            "std_green": stats.std_green,
            "max_green": stats.max_green,
            "method_used": request.method,
            "threshold_used": threshold,
        },
        "artifacts": {
            "vegetation_mask": artifact(&mask_path, bounds.as_deref()),
            "detection_overlay": artifact(&overlay_path, bounds.as_deref()),
        },
        "error": null,
    }))
}

fn resolve_output_dir(requested: &str, output: &Path) -> Result<PathBuf> {
    let absolute =
        std::path::absolute(output).map_err(|error| AnalysisError::Io(error.to_string()))?;
    let dir = if !requested.is_empty()
        && !requested.starts_with("/absolute/")
        && fs::create_dir_all(requested).is_ok()
    {
        Path::new(requested)
    } else {
        let fallback = absolute.parent().unwrap_or(Path::new(""));
        fs::create_dir_all(fallback).map_err(|error| AnalysisError::Io(error.to_string()))?;
        fallback
    };
    Ok(dir.to_path_buf())
}

fn artifact(path: &str, bounds: Option<&[f64]>) -> Value {
    match bounds {
        Some(bounds) => json!({ "file_path": path, "format": "image/png", "bounds": bounds }),
        None => json!({ "file_path": path, "format": "image/png" }),
    }
}

fn failure_result(execution_id: &str, duration_ms: u64, error: &str) -> Value {
    json!({
        "execution_id": execution_id,
        "status": "failure",
        "execution_time_ms": duration_ms,
        "metrics": {},
        "artifacts": {},
        "error": error,
    })
}

fn read_payload(path: &str) -> Result<Value> {
    let text = fs::read_to_string(path).map_err(|error| AnalysisError::Io(error.to_string()))?;
    let payload: Value =
        serde_yaml::from_str(&text).map_err(|error| AnalysisError::Value(error.to_string()))?;
    if !payload.is_object() {
        return Err(AnalysisError::Value(
            "Input YAML payload must be a mapping".into(),
        ));
    }
    Ok(payload)
}

fn write_yaml(path: &Path, value: &Value) -> Result<()> {
    let text =
        serde_yaml::to_string(value).map_err(|error| AnalysisError::Io(error.to_string()))?;
    fs::write(path, text).map_err(|error| AnalysisError::Io(error.to_string()))
}

fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}
