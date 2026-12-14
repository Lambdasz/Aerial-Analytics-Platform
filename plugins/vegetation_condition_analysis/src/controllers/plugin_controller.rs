//! Controller orkestrasi kontrak plugin Module 2: `--healthcheck`, eksekusi YAML, serta streaming progres.

use std::path::Path;
use std::time::Instant;

use serde_json::Value;

use crate::contract_check::{validate_parameters, MANIFEST_YAML};
use crate::controllers::io_adapter::{
    load_manifest_metadata, load_raw_image, read_yaml_payload, resolve_canopy_from_source,
    resolve_output_dir, write_plugin_artifacts, write_yaml_file, ArtifactWriteContext,
};
use crate::domain::{analyze_vegetation_scene, resolve_bounds};
use crate::models::{AnalysisInput, PipelineConfig, PluginError, Result, VegetationAnalysisOutput};
use crate::utils::{
    aoi_ring, parse_canopy_source, parse_pipeline_config, parse_plot_requests, resolve_grid_size,
};
use crate::views::{
    build_execution_result_value, failure_result, format_progress_line, healthcheck_payload,
    ResultBuildSpec,
};

/// Menghasilkan payload `--healthcheck` plugin Module 2 yang membaca metadata dari `plugin.yaml`.
///
/// # Returns
/// Objek [`Value`] status kesehatan beserta kesiapan seluruh dependensi crate.
///
/// # Examples
/// ```
/// use vegetation_condition::controllers::healthcheck_info;
///
/// let info = healthcheck_info();
/// assert_eq!(info["status"], "healthy");
/// assert_eq!(info["runtime"], "rust");
/// ```
pub fn healthcheck_info() -> Value {
    let (plugin_id, version) = load_manifest_metadata();
    healthcheck_payload((&plugin_id, &version))
}

/// Memancarkan satu baris progres eksekusi ke stdout sesuai protokol supervisor Module 2.
fn emit_progress(exec_id: &str, pct_and_stage: (u8, &str)) {
    println!("{}", format_progress_line(exec_id, pct_and_stage));
}

/// Menjalankan orkestrasi penuh eksekusi plugin dari nilai payload YAML hingga objek hasil akhir.
///
/// # Arguments
/// * `payload` - Referensi objek payload eksekusi yang telah didekode dari `payload.yaml`.
/// * `out_and_start` - Pasangan `(output_path, instant_start)`.
///
/// # Returns
/// Objek [`Value`] hasil eksekusi yang mematuhi `execution_result.schema.yaml`.
///
/// # Errors
/// Mengembalikan [`crate::models::PluginError`] bila pemuatan citra, isolasi kanopi, atau penyimpanan artefak gagal.
pub fn execute_payload(payload: &Value, out_and_start: (&Path, Instant)) -> Result<Value> {
    let (output_path, start) = out_and_start;
    let exec_id = payload["execution_id"].as_str().unwrap_or("exec_unknown");
    let output_dir = resolve_output_dir(payload, output_path)?;
    let image_path_str = payload["target"]["image_path"].as_str().unwrap_or("");
    let image_path = Path::new(image_path_str);
    let parameters = &payload["parameters"];
    validate_parameters(MANIFEST_YAML, parameters).map_err(PluginError::Value)?;

    emit_progress(exec_id, (10, "loading_image"));
    let raw_rgb = load_raw_image(image_path)?;

    emit_progress(exec_id, (25, "isolating_canopy"));
    let canopy_source = parse_canopy_source(parameters)?;
    let canopy = resolve_canopy_from_source(&raw_rgb, &canopy_source)?;
    let ring = aoi_ring(payload);
    let base_config = parse_pipeline_config(parameters)?;
    let config = PipelineConfig {
        grid_size: resolve_grid_size(parameters, ring.is_some()),
        ..base_config
    };
    let bounds = resolve_bounds(payload, (raw_rgb.width, raw_rgb.height));

    let (plot_requests, plot_parse_warning) = match parse_plot_requests(parameters) {
        Ok(reqs) => (reqs, None),
        Err(msg) => (Vec::new(), Some(msg)),
    };

    let image_name = image_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| image_path_str.to_string());

    emit_progress(exec_id, (55, "analyzing_condition"));
    let analyzed = analyze_vegetation_scene(&AnalysisInput {
        image_name: &image_name,
        raw_rgb: &raw_rgb,
        canopy: &canopy,
        config: &config,
        bounds,
        aoi_ring: ring.as_deref(),
        plot_requests: &plot_requests,
    })?;

    let merged_warnings: Vec<String> = analyzed
        .warnings
        .iter()
        .cloned()
        .chain(plot_parse_warning)
        .collect();

    let output = VegetationAnalysisOutput {
        warnings: merged_warnings,
        ..analyzed
    };

    emit_progress(exec_id, (85, "writing_artifacts"));
    let artifacts = write_plugin_artifacts(
        &output,
        &ArtifactWriteContext {
            exec_id,
            output_dir: &output_dir,
            bounds,
            aoi_ring: ring.as_deref(),
        },
    )?;

    emit_progress(exec_id, (100, "completed"));
    Ok(build_execution_result_value(&ResultBuildSpec {
        execution_id: exec_id,
        execution_time_ms: start.elapsed().as_millis() as u64,
        output: &output,
        artifacts,
    }))
}

/// Titik masuk eksekusi plugin Module 2 (`--input <payload.yaml> --output <result.yaml>`).
///
/// # Arguments
/// * `input_path` - Path berkas payload YAML masukan.
/// * `output_path` - Path berkas YAML hasil eksekusi.
///
/// # Returns
/// `0` bila eksekusi berhasil dan hasil ditulis, atau `1` saat terjadi galat.
///
/// # Examples
/// ```
/// use std::time::{SystemTime, UNIX_EPOCH};
/// use vegetation_condition::controllers::run_analysis;
///
/// let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
/// let out = std::env::temp_dir().join(format!("aap_m6_missing_{stamp}.yaml"));
/// assert_eq!(run_analysis("missing_payload_xyz.yaml", &out.to_string_lossy()), 1);
/// let _ = std::fs::remove_file(out);
/// ```
pub fn run_analysis(input_path: &str, output_path: &str) -> i32 {
    let start = Instant::now();
    let in_path = Path::new(input_path);
    let out_path = Path::new(output_path);

    let payload = read_yaml_payload(in_path);
    let outcome = payload
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|p| execute_payload(p, (out_path, start)).map_err(|e| e.to_string()));

    match outcome {
        Ok(result) => match write_yaml_file(out_path, &result) {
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
            let _ = write_yaml_file(out_path, &failure_result(exec_id, (duration_ms, &msg)));
            eprintln!("Analysis failed: {msg}");
            1
        }
    }
}
