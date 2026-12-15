//! Proyeksi murni dokumen hasil YAML (`result.yaml`), `--healthcheck`, progres stdout, serta ringkasan CSV.

use serde_json::{json, Map, Value};

use crate::models::{ArtifactRecord, VegetationAnalysisOutput};
use crate::utils::{round6, round_decimals};

/// Spesifikasi konteks pinjaman perakit struktur hasil eksekusi Module 2.
pub struct ResultBuildSpec<'a> {
    /// Pengenal eksekusi dari payload masukan.
    pub execution_id: &'a str,
    /// Lama eksekusi terukur dalam milidetik.
    pub execution_time_ms: u64,
    /// Referensi hasil analisis lengkap Modul 6.
    pub output: &'a VegetationAnalysisOutput,
    /// Daftar catatan artefak tergenerasi ([`ArtifactRecord`]).
    pub artifacts: Vec<ArtifactRecord>,
}

/// Satu baris ringkasan statistik eksperimen yang diekspor ke `module6_experiment_summary.csv`.
pub struct ExperimentSummaryRow {
    /// Nama berkas citra drone.
    pub image_name: String,
    /// Jumlah total piksel citra.
    pub total_pixels: usize,
    /// Jumlah piksel kanopi aktif.
    pub vegetation_pixels: usize,
    /// Persentase tutupan kanopi aktif.
    pub vegetation_coverage_pct: f64,
    /// Rata-rata indeks VARI pada kanopi aktif.
    pub mean_vari: f64,
    /// Rata-rata sudut *Hue* HSL (derajat) pada kanopi aktif.
    pub mean_hue_deg: f64,
    /// Persentase kanopi kondisi *Vigorous*.
    pub vigorous_pct: f64,
    /// Persentase kanopi kondisi *Moderate Stress*.
    pub moderate_stress_pct: f64,
    /// Persentase kanopi kondisi *Severe Stress*.
    pub severe_stress_pct: f64,
    /// Persentase kanopi mengalami klorosis/menguning.
    pub yellowing_pct: f64,
    /// Persentase kanopi mengalami nekrosis/mengering.
    pub browning_pct: f64,
}

impl ExperimentSummaryRow {
    /// Membentuk [`ExperimentSummaryRow`] dari luaran pipeline [`VegetationAnalysisOutput`].
    pub fn from_output(output: &VegetationAnalysisOutput) -> Self {
        Self {
            image_name: output.image_name.clone(),
            total_pixels: output.total_pixels,
            vegetation_pixels: output.vegetation_pixels,
            vegetation_coverage_pct: output.vegetation_coverage_pct,
            mean_vari: output.mean_vari,
            mean_hue_deg: output.color_stats.mean_hue_deg,
            vigorous_pct: output.condition_stats.vigorous_pct,
            moderate_stress_pct: output.condition_stats.moderate_pct,
            severe_stress_pct: output.condition_stats.severe_pct,
            yellowing_pct: output.yellowing_pct,
            browning_pct: output.browning_pct,
        }
    }
}

/// Merakit entri objek artefak sesuai skema `execution_result.schema.yaml`.
fn artifact_entry_value(record: &ArtifactRecord) -> Value {
    let map: Map<String, Value> = [
        ("file_path".to_string(), json!(record.file_path)),
        ("format".to_string(), json!(record.format)),
    ]
    .into_iter()
    .chain(
        record
            .bounds
            .map(|b| ("bounds".to_string(), json!(b.as_array()))),
    )
    .collect();
    Value::Object(map)
}

/// Merakit nilai hasil eksekusi lengkap sesuai kontrak `execution_result.schema.yaml`.
///
/// # Arguments
/// * `spec` - Referensi [`ResultBuildSpec`].
///
/// # Returns
/// [`Value`] siap diserialisasikan ke YAML oleh `controllers::io_adapter`.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::analyze_vegetation_scene;
/// use vegetation_condition::models::{AnalysisInput, BinaryMask, PipelineConfig};
/// use vegetation_condition::views::{build_execution_result_value, ResultBuildSpec};
///
/// let raw = RgbArray { width: 1, height: 1, pixels: vec![[30.0, 180.0, 30.0]] };
/// let canopy = BinaryMask { width: 1, height: 1, data: vec![1] };
/// let cfg = PipelineConfig::canonical();
/// let out = analyze_vegetation_scene(&AnalysisInput {
///     image_name: "a.png", raw_rgb: &raw, canopy: &canopy, config: &cfg,
///     bounds: None, aoi_ring: None, plot_requests: &[],
/// })?;
/// let res = build_execution_result_value(&ResultBuildSpec {
///     execution_id: "exec_1", execution_time_ms: 10, output: &out, artifacts: vec![],
/// });
/// assert_eq!(res["execution_id"], "exec_1");
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn build_execution_result_value(spec: &ResultBuildSpec<'_>) -> Value {
    let out = spec.output;
    let artifacts_map: Map<String, Value> = spec
        .artifacts
        .iter()
        .map(|record| (record.key.clone(), artifact_entry_value(record)))
        .collect();

    let status = if out.warnings.is_empty() {
        "success"
    } else {
        "warning"
    };
    let error_field = if out.warnings.is_empty() {
        Value::Null
    } else {
        json!(out.warnings.join("; "))
    };

    json!({
        "execution_id": spec.execution_id,
        "status": status,
        "execution_time_ms": spec.execution_time_ms,
        "metrics": {
            "total_pixels": out.total_pixels,
            "vegetation_pixels": out.vegetation_pixels,
            "vegetation_coverage_pct": round6(out.vegetation_coverage_pct),
            "mean_vari": round6(out.mean_vari),
            "mean_r": round6(out.color_stats.mean_r),
            "mean_g": round6(out.color_stats.mean_g),
            "mean_b": round6(out.color_stats.mean_b),
            "std_r": round6(out.color_stats.std_r),
            "std_g": round6(out.color_stats.std_g),
            "std_b": round6(out.color_stats.std_b),
            "mean_hue_deg": round6(out.color_stats.mean_hue_deg),
            "mean_saturation": round6(out.color_stats.mean_saturation),
            "vigorous_pct": round6(out.condition_stats.vigorous_pct),
            "moderate_stress_pct": round6(out.condition_stats.moderate_pct),
            "severe_stress_pct": round6(out.condition_stats.severe_pct),
            "dominant_condition": out.dominant_condition,
            "yellowing_pct": round6(out.yellowing_pct),
            "browning_pct": round6(out.browning_pct),
            "grid_cells": out.cells.len(),
            "plots_analyzed": out.plots.len(),
            "highest_plot_id": out.highest_plot_id,
            "lowest_plot_id": out.lowest_plot_id,
        },
        "artifacts": Value::Object(artifacts_map),
        "error": error_field,
    })
}

/// Membangun objek hasil kegagalan berstatus `"failure"` sesuai skema `execution_result.schema.yaml`.
///
/// # Arguments
/// * `exec_id` - Pengenal eksekusi dari payload atau `"unknown"`.
/// * `timing_and_error` - Pasangan `(execution_time_ms, error_message)`.
///
/// # Returns
/// Objek [`Value`] berstatus `"failure"`.
pub fn failure_result(exec_id: &str, timing_and_error: (u64, &str)) -> Value {
    let (duration_ms, error) = timing_and_error;
    json!({
        "execution_id": exec_id,
        "status": "failure",
        "execution_time_ms": duration_ms,
        "metrics": {},
        "artifacts": {},
        "error": error,
    })
}

/// Membentuk objek status kesehatan plugin (`--healthcheck`) untuk diserialisasikan oleh controller.
///
/// # Arguments
/// * `id_and_ver` - Pasangan `(plugin_id, version)` dari `plugin.yaml`.
///
/// # Returns
/// Objek [`Value`] sesuai harapan parser `plugin_manager::registry_core::parse_healthcheck_value`.
///
/// # Examples
/// ```
/// use vegetation_condition::views::healthcheck_payload;
///
/// let h = healthcheck_payload(("vegetation-condition-analysis", "1.0.0"));
/// assert_eq!(h["status"], "healthy");
/// assert_eq!(h["dependencies"]["serde_yaml"], "available");
/// ```
pub fn healthcheck_payload(id_and_ver: (&str, &str)) -> Value {
    let (plugin_id, version) = id_and_ver;
    json!({
        "status": "healthy",
        "plugin_id": plugin_id,
        "version": version,
        "runtime": "rust",
        "dependencies": {
            "rgb_vegetation": "available",
            "image": "available",
            "serde": "available",
            "serde_yaml": "available",
            "serde_json": "available"
        }
    })
}

/// Memformat satu baris progres terstruktur sesuai protokol stdout Module 2 (`PROGRESS: {...}`).
///
/// # Arguments
/// * `exec_id` - Pengenal job eksekusi (`execution_id`).
/// * `pct_and_stage` - Pasangan `(percent, stage_name)`.
///
/// # Returns
/// Baris teks berawalan `PROGRESS:` siap cetak ke stdout.
///
/// # Examples
/// ```
/// use vegetation_condition::views::format_progress_line;
///
/// let line = format_progress_line("exec_1", (50, "analyzing_condition"));
/// assert!(line.starts_with("PROGRESS:"));
/// ```
pub fn format_progress_line(exec_id: &str, pct_and_stage: (u8, &str)) -> String {
    let (percent, stage) = pct_and_stage;
    format!(
        "PROGRESS: {}",
        json!({
            "job_id": exec_id,
            "percent": percent.min(100),
            "stage": stage,
        })
    )
}

/// Memformat satu [`ExperimentSummaryRow`] menjadi satu baris CSV terurut.
fn format_csv_row(row: &ExperimentSummaryRow) -> String {
    format!(
        "{},{},{},{},{},{},{},{},{},{},{}",
        row.image_name,
        row.total_pixels,
        row.vegetation_pixels,
        round_decimals(row.vegetation_coverage_pct, 4),
        round_decimals(row.mean_vari, 4),
        round_decimals(row.mean_hue_deg, 2),
        round_decimals(row.vigorous_pct, 2),
        round_decimals(row.moderate_stress_pct, 2),
        round_decimals(row.severe_stress_pct, 2),
        round_decimals(row.yellowing_pct, 2),
        round_decimals(row.browning_pct, 2),
    )
}

/// Merender seluruh baris [`ExperimentSummaryRow`] menjadi teks CSV lengkap dengan header baku.
///
/// # Arguments
/// * `rows` - Irisan daftar baris hasil eksperimen.
///
/// # Returns
/// String CSV lengkap siap tulis ke berkas.
pub fn format_summary_csv(rows: &[ExperimentSummaryRow]) -> String {
    let header = "image_name,total_pixels,vegetation_pixels,vegetation_coverage_pct,mean_vari,mean_hue_deg,vigorous_pct,moderate_stress_pct,severe_stress_pct,yellowing_pct,browning_pct";
    std::iter::once(header.to_string())
        .chain(rows.iter().map(format_csv_row))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}
