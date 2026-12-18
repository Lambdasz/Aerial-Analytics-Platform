//! Modul 4 mengubah citra RGB menjadi mask vegetasi, overlay, dan metrik.
//!
//! Alur aplikasi: CLI → controller → payload, analisis, dan I/O gambar.

#![warn(missing_docs)]

pub mod contract_check;
mod controller;
mod domain;
mod io;
mod payload;

pub use controller::run_analysis;
pub use domain::analysis::{
    analyze_green_pixels, apply_threshold, calculate_vegetation_index, count_green_pixels,
    default_threshold,
};
pub use domain::models::{AnalysisError, GreenStats, Result, RgbArray};
pub use io::health::healthcheck_info;
pub use io::image_io::load_image;

#[cfg(test)]
mod tests;
