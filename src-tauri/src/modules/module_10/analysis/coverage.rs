#![allow(dead_code)]

//! Vegetation coverage measurement and delta calculation (Module 10.3).

use std::path::Path;

use image::DynamicImage;
use serde::Serialize;

use crate::modules::module_10::errors::{CoverageError, TemporalChangeError};

/// Longest edge (in pixels) analysed when falling back to direct ExG computation.
pub const MAX_ANALYSIS_EDGE: u32 = 1024;

/// Minimum `2G - R - B` (0-255 scale) for a pixel to count as vegetation.
pub const EXCESS_GREEN_THRESHOLD: f32 = 20.0;

/// Result of measuring vegetation coverage on one image.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VegetationCoverage {
    /// Number of pixels sampled.
    pub sampled_pixels: u64,
    /// Number of sampled pixels classified as vegetation.
    pub vegetation_pixels: u64,
    /// Share of sampled pixels that are vegetation, in percent.
    pub coverage_percent: f64,
}

/// 10.3 Vegetation Coverage Change expressed in percentage points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct VegetationCoverageChange {
    /// Coverage before, in percent.
    pub before: f64,
    /// Coverage after, in percent.
    pub after: f64,
    /// After minus before, in percentage points.
    pub change: f64,
}

/// Counts vegetation pixels in an RGB8 buffer (`r, g, b, ...`). Pure.
pub fn coverage_from_rgb(rgb: &[u8]) -> Result<VegetationCoverage, CoverageError> {
    let (pixels, _trailing) = rgb.as_chunks::<3>();
    let sampled_pixels = pixels.len() as u64;
    if sampled_pixels == 0 {
        return Err(CoverageError::EmptyImage);
    }

    let vegetation_pixels = pixels
        .iter()
        .filter(|pixel| is_vegetation(pixel[0], pixel[1], pixel[2]))
        .count() as u64;

    Ok(VegetationCoverage {
        sampled_pixels,
        vegetation_pixels,
        coverage_percent: vegetation_pixels as f64 / sampled_pixels as f64 * 100.0,
    })
}

/// Measures vegetation coverage of an image file on disk. I/O edge.
pub fn coverage_from_image_path(path: &Path) -> Result<VegetationCoverage, CoverageError> {
    let image = image::open(path).map_err(|source| CoverageError::ReadImage {
        path: path.display().to_string(),
        source,
    })?;

    let image = downscale(image);
    let rgb = image.to_rgb8();

    coverage_from_rgb(rgb.as_raw())
}

fn downscale(image: DynamicImage) -> DynamicImage {
    if image.width() > MAX_ANALYSIS_EDGE || image.height() > MAX_ANALYSIS_EDGE {
        image.thumbnail(MAX_ANALYSIS_EDGE, MAX_ANALYSIS_EDGE)
    } else {
        image
    }
}

/// Excess Green Index (ExG): `2G - R - B > EXCESS_GREEN_THRESHOLD`. Pure.
///
/// Scientific references:
/// - Woebbecke, D. M., Meyer, G. E., Von Bargen, K., & Mortensen, D. A. (1995).
///   *Color indices for weed identification under various soil, residue, and lighting conditions.*
///   Transactions of the ASAE, 38(1), 259–269. (Introduces `ExG = 2g - r - b` for RGB vegetation
///   segmentation.)
/// - Meyer, G. E., & Neto, J. C. (2008). *Verification of color vegetation indices for automated
///   crop imaging applications.* Computers and Electronics in Agriculture, 63(2), 282–293.
pub fn is_vegetation(red: u8, green: u8, blue: u8) -> bool {
    let (red, green, blue) = (f32::from(red), f32::from(green), f32::from(blue));
    2.0 * green - red - blue > EXCESS_GREEN_THRESHOLD
}

/// Computes percent (`%`) vegetation coverage change between two validated coverages. Pure.
///
/// Validation range `0.0..=100.0` enforces bounded fractional canopy/vegetation cover
/// (`%` of valid footprint area) per FAO FRA 2020 (10% canopy threshold) and Lu et al. (2004)
/// *Change detection techniques*, Int. J. Remote Sensing, 25(12), 2365–2407.
pub fn calculate_vegetation_change(
    before_coverage: f64,
    after_coverage: f64,
) -> Result<VegetationCoverageChange, TemporalChangeError> {
    let validate = |value: f64| -> Result<f64, TemporalChangeError> {
        if !value.is_finite() {
            return Err(TemporalChangeError::NonFiniteValue { value });
        }
        if !(0.0..=100.0).contains(&value) {
            return Err(TemporalChangeError::CoverageOutOfRange { value });
        }
        Ok(value)
    };

    let before = validate(before_coverage)?;
    let after = validate(after_coverage)?;

    Ok(VegetationCoverageChange {
        before,
        after,
        change: after - before,
    })
}

impl VegetationCoverageChange {
    /// Maps the 10.3 result onto the `{ before, after, delta }` contract shape.
    pub fn to_contract_json(self) -> serde_json::Value {
        serde_json::json!({
            "before": self.before,
            "after": self.after,
            "delta": self.change,
        })
    }
}
