#![deny(clippy::too_many_arguments)]
#![deny(clippy::correctness)]
#![deny(missing_docs)]
#![warn(clippy::perf)]

//! # Module 6 — Pure Functional MVC RGB Vegetation Condition Analysis
//!
//! Pustaka serta binary plugin analisis kondisi vegetasi berbasis citra udara RGB tampak
//! yang dibangun dengan arsitektur **MVC + Domain + Utils (*Functional Core / Imperative Shell*)**:
//! - **100% Immutable & Pure Functional**: Tanpa perubahan keadaan di tempat, tanpa perulangan imperatif,
//!   dan seluruh agregasi memakai komposisi iterator serta akumulator `.fold(...)` yang *immutable*.
//! - **Aritas Parameter Tetap ($\le 2$)**: Ditegakkan ketat oleh `#![deny(clippy::too_many_arguments)]`.
//! - **Integrasi Langsung Modul 4 & Kontrak YAML Modul 2**: Bergantung langsung ke crate
//!   `rgb-vegetation-detection` (`rgb_vegetation`) dan mematuhi `plugin.yaml`, `--input <payload.yaml>`,
//!   `--output <result.yaml>`, serta streaming progres `PROGRESS:`.
//!
//! ## Struktur Arsitektur MVC
//! - [`models`] — Konstanta ilmiah, `PluginError`, tipe domain/spasial *immutable*, & akumulator *fold*.
//! - [`utils`] — Primitif matematika, konversi `RGB <-> HSL`, dan parser parameter YAML/JSON bersama.
//! - [`domain`] — Logika analitik murni M6.0–M6.7 (*adapter*, VARI, RGB/HSL, kondisi, klorosis, nekrosis, georef, zonasi/plot, & pipeline).
//! - [`views`] — Proyeksi murni luaran YAML, GeoJSON, gambar RGBA, serta perender panel komparatif 2×3.
//! - [`controllers`] — Koordinasi argumen CLI, eksekusi kontrak Module 2, dan adaptor I/O disk tipis.

pub mod contract_check;
pub mod controllers;
pub mod domain;
pub mod models;
pub mod utils;
pub mod views;

pub use controllers::{
    discover_image_assets, generate_multipanel_visualization, healthcheck_info,
    load_manifest_metadata, load_mask_file, load_raw_image, resolve_canopy_from_source,
    run_analysis, write_condition_png, write_json_file, write_mask_png, write_summary_csv,
    write_yaml_file, ArtifactWriteContext, MaskPngSpec,
};
pub use domain::{
    analyze_color_characteristics, analyze_vegetation_scene, apply_aoi_selector, bounds_from_aoi,
    bounds_from_geometry, bounds_from_gps_metadata, calculate_green_intensity,
    calculate_mean_canopy_vari, calculate_vari_grid, cell_dominant, classify_condition_grid,
    classify_vegetation_condition, compare_plots, denormalize_rgb, detect_browning,
    detect_canopy_chromatic, detect_canopy_module4, detect_yellowing, dominant_condition,
    evaluate_plot, generate_zonation, generate_zonation_with_aoi, is_active_canopy_pixel,
    make_browning_predicate, make_condition_classifier, make_yellowing_predicate, normalize_rgb,
    point_in_polygon, polygon_pixel_mask, rank_plots_descending, resolve_bounds, resolve_gsd,
    summarize_condition_stats, summarize_module4_metrics, validate_mask_dimensions,
    Module4MaskSpec,
};
pub use models::*;
pub use utils::{
    aoi_ring, canopy_hit_percentage, hsl_to_rgb, number_param, parse_bounds_override,
    parse_canopy_source, parse_pipeline_config, parse_plot_requests, pixel_brightness,
    pixel_chromatic_exg, pixel_rbvi, pixel_vari, resolve_grid_size, rgb_to_hsl, round6,
    round_decimals, safe_pct_round6, safe_percentage, sortable_f64_key,
};
pub use views::{
    build_execution_result_value, clip_ring_to_rect, condition_class_rgba, condition_style,
    failure_result, format_progress_line, format_summary_csv, healthcheck_payload, plots_geojson,
    project_condition_rgba, project_tinted_mask_rgba, render_multipanel_image, zonation_geojson,
    zonation_geojson_with_aoi, ConditionStyle, ExperimentSummaryRow, PanelRenderSpec,
    ResultBuildSpec,
};
