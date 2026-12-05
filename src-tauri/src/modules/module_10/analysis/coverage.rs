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
    pub sampled_pixels: u64,
    pub vegetation_pixels: u64,
    pub coverage_percent: f64,
}

/// 10.3 Vegetation Coverage Change expressed in percentage points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct VegetationCoverageChange {
    pub before: f64,
    pub after: f64,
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

/// Excess green index: green must dominate both red and blue by a margin. Pure.
pub fn is_vegetation(red: u8, green: u8, blue: u8) -> bool {
    let (red, green, blue) = (f32::from(red), f32::from(green), f32::from(blue));
    2.0 * green - red - blue > EXCESS_GREEN_THRESHOLD
}

/// Computes percentage-point vegetation change between two validated coverages. Pure.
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
