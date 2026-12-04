//! Modul 4 mengubah citra RGB menjadi mask vegetasi, overlay, dan metrik.
//!
//! Alur aplikasi: CLI → controller → payload, analisis, dan I/O gambar.
//! Biner eksperimen menggunakan fungsi deteksi dan penulisan mask yang sama.

pub mod cli;
pub mod contract_check;
mod controller;
mod domain;
mod io;
mod payload;

pub use controller::run_analysis;
pub use domain::analysis::{
    analyze_green_pixels, apply_threshold, calculate_vegetation_index, count_green_pixels,
    default_threshold, detect_vegetation, visualize_detection,
};
pub use domain::geometry::{
    calculate_bounds_from_geometry, calculate_bounds_from_gps, calculate_gsd,
    calculate_gsd_from_hfov,
};
pub use domain::models::{AnalysisError, GreenStats, Result, RgbArray};
pub use io::health::{healthcheck_info, load_manifest_metadata};
pub use io::image_io::{generate_mask_artifact, load_image, save_rgb_artifact};

#[cfg(test)]
mod tests;
