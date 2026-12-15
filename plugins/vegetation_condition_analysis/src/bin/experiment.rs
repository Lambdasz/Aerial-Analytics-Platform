#![deny(clippy::too_many_arguments)]
#![deny(clippy::correctness)]
#![deny(missing_docs)]
#![warn(clippy::perf)]

//! Runner eksperimen batch mandiri (`experiment`) Modul 6 terintegrasi Modul 4.
//!
//! Memindai direktori aset citra drone, menjalankan isolasi kanopi (`auto` atau `module4`)
//! serta pipeline analitik lengkap M6.1–M6.7, merender panel komparatif 2x3 beserta masker
//! layer ke `--out`, dan mengekspor tabel ringkasan `module6_experiment_summary.csv`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use vegetation_condition::controllers::{
    discover_image_assets, generate_multipanel_visualization, load_raw_image, parse_experiment_cli,
    resolve_canopy_from_source, resolve_default_images_dir, write_condition_png, write_mask_png,
    write_summary_csv, ExperimentCliAction, MaskPngSpec,
};
use vegetation_condition::domain::analyze_vegetation_scene;
use vegetation_condition::models::{
    AnalysisInput, CanopyMaskSource, PipelineConfig, PluginError, Result, VegetationAnalysisOutput,
    BROWNING_TINT_RGB, YELLOWING_TINT_RGB,
};
use vegetation_condition::views::ExperimentSummaryRow;

const HELP: &str = "\
Module 6 - Batch Experiment Runner (Pure Functional MVC Rust)

Usage:
    experiment [--images <dir>] [--out <dir>] [--mask-source auto|module4] [--method ExG|ExR|VARI] [--threshold <0.0..1.0>]";

/// Konfigurasi siap jalan bagi eksekusi batch eksperimen.
struct BatchConfig {
    images_dir: PathBuf,
    output_dir: PathBuf,
    mask_source: CanopyMaskSource,
}

/// Hasil pemrosesan satu citra drone pada pipeline eksperimen.
struct ProcessedAsset {
    row: ExperimentSummaryRow,
    log_block: String,
}

/// Memformat blok rincian analitik serta path panel yang tersimpan dari satu citra.
fn format_asset_log(output: &VegetationAnalysisOutput, panel_path: &Path) -> String {
    format!(
        "  * Total Pixels:        {}\n  * Canopy Pixels (M4):  {} ({:.2}%)\n  * M4 Green Mean/Max:   {:.2} / {:.1}\n  * Mean VARI Index:     {:.4}\n  * Mean Canopy Hue:     {:.2} deg\n  * Condition Classes:   Vigorous: {:.2}% | Mod. Stress: {:.2}% | Sev. Stress: {:.2}%\n  * Foliar Yellowing:    {:.2}%\n  * Foliar Browning:     {:.2}%\n  * Saved Visual Panel:  {}",
        output.total_pixels,
        output.vegetation_pixels,
        output.vegetation_coverage_pct,
        output.module4_metrics.mean_green,
        output.module4_metrics.max_green,
        output.mean_vari,
        output.color_stats.mean_hue_deg,
        output.condition_stats.vigorous_pct,
        output.condition_stats.moderate_pct,
        output.condition_stats.severe_pct,
        output.yellowing_pct,
        output.browning_pct,
        panel_path.display()
    )
}

/// Memproses satu berkas citra drone melewati pipeline Modul 4 + Modul 6 dan menyimpan seluruh PNG keluarannya.
fn process_single_asset(img_path: &Path, cfg: &BatchConfig) -> Result<ProcessedAsset> {
    let image_name = img_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| img_path.to_string_lossy().into_owned());
    let stem = img_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "sample".to_string());

    let raw_rgb = load_raw_image(img_path)?;
    let canopy = resolve_canopy_from_source(&raw_rgb, &cfg.mask_source)?;
    let pipeline_cfg = PipelineConfig::canonical();
    let output = analyze_vegetation_scene(&AnalysisInput {
        image_name: &image_name,
        raw_rgb: &raw_rgb,
        canopy: &canopy,
        config: &pipeline_cfg,
        bounds: None,
        aoi_ring: None,
        plot_requests: &[],
    })?;

    let panel_path = generate_multipanel_visualization(&output, &cfg.output_dir)?;
    write_condition_png(
        &output,
        &cfg.output_dir.join(format!("{stem}_condition_map.png")),
    )?;
    write_mask_png(
        &output.yellowing_mask,
        &MaskPngSpec {
            path: &cfg.output_dir.join(format!("{stem}_yellowing_mask.png")),
            tint: YELLOWING_TINT_RGB,
        },
    )?;
    write_mask_png(
        &output.browning_mask,
        &MaskPngSpec {
            path: &cfg.output_dir.join(format!("{stem}_browning_mask.png")),
            tint: BROWNING_TINT_RGB,
        },
    )?;

    Ok(ProcessedAsset {
        row: ExperimentSummaryRow::from_output(&output),
        log_block: format_asset_log(&output, &panel_path),
    })
}

/// Memformat satu baris ringkasan tabel konsol eksperimen.
fn format_summary_table_row(row: &ExperimentSummaryRow) -> String {
    format!(
        "{:<18} | {:>9.2}% | {:>10.4} | {:>8.1}d | {:>10.1}% | {:>9.1}% | {:>9.1}% | {:>8.1}% | {:>7.1}%",
        row.image_name,
        row.vegetation_coverage_pct,
        row.mean_vari,
        row.mean_hue_deg,
        row.vigorous_pct,
        row.moderate_stress_pct,
        row.severe_stress_pct,
        row.yellowing_pct,
        row.browning_pct
    )
}

/// Mencatat progres dan memproses satu aset citra terindeks `(idx, path, total)` dalam batch eksperimen.
fn process_indexed_asset(
    indexed: (usize, &Path, usize),
    cfg: &BatchConfig,
) -> Result<ProcessedAsset> {
    let (idx, path, total) = indexed;
    println!(
        "\nProcessing [{}/{}]: {} ...",
        idx + 1,
        total,
        path.display()
    );
    process_single_asset(path, cfg).inspect(|item| println!("{}", item.log_block))
}

/// Menjalankan eksperimen batch di atas direktori citra masukan serta menulis tabel CSV ringkasan.
fn run_batch(cfg: &BatchConfig) -> Result<()> {
    println!("\n================================================================================");
    println!(" AERIAL ANALYTICS PLATFORM - MODULE 6 EXPERIMENTAL SUITE (PURE MVC RUST)");
    println!(" Quantitative RGB Vegetation Condition Analysis | Integrated with Module 4");
    println!("================================================================================\n");

    let image_paths = discover_image_assets(&cfg.images_dir);
    if image_paths.is_empty() {
        return Err(PluginError::FileNotFound(format!(
            "No valid aerial image assets discovered in '{}'",
            cfg.images_dir.display()
        )));
    }

    println!("Discovered {} aerial image asset(s):", image_paths.len());
    image_paths
        .iter()
        .enumerate()
        .for_each(|(idx, p)| println!("  [{}] {}", idx + 1, p.display()));

    let total_assets = image_paths.len();
    let processed: Vec<ProcessedAsset> = image_paths
        .iter()
        .enumerate()
        .map(|(idx, path)| process_indexed_asset((idx, path.as_path(), total_assets), cfg))
        .collect::<Result<Vec<_>>>()?;

    let rows: Vec<ExperimentSummaryRow> = processed.into_iter().map(|p| p.row).collect();
    let csv_path = cfg.output_dir.join("module6_experiment_summary.csv");
    write_summary_csv(&rows, &csv_path)?;

    let header = format!(
        "{:<18} | {:<10} | {:<10} | {:<9} | {:<11} | {:<10} | {:<10} | {:<9} | {:<8}",
        "Image Name",
        "Veg Cov %",
        "Mean VARI",
        "Mean Hue",
        "Vigorous %",
        "Mod Str %",
        "Sev Str %",
        "Yellow %",
        "Brown %"
    );
    let separator = "-".repeat(header.len());
    println!("\n{separator}\n{header}\n{separator}");
    rows.iter()
        .for_each(|row| println!("{}", format_summary_table_row(row)));
    println!("{separator}");
    println!("Summary CSV written to: {}", csv_path.display());

    Ok(())
}

/// Titik masuk eksekusi binary `experiment`.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_experiment_cli(&args) {
        Ok(ExperimentCliAction::Help) => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        Ok(ExperimentCliAction::Run {
            images_arg,
            output_dir,
            mask_source,
        }) => {
            let cfg = BatchConfig {
                images_dir: resolve_default_images_dir(images_arg.as_deref()),
                output_dir,
                mask_source,
            };
            match run_batch(&cfg) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("Experiment execution failed: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(err) => {
            eprintln!("Experiment execution failed: {err}");
            ExitCode::FAILURE
        }
    }
}
