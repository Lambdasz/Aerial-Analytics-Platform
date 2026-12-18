//! Vegetation coverage percentage, classification, and surface area metrics (Module 5 §3).
//!
//! Pure functional aggregation on binary canopy masks.

use crate::types::{BinaryMask, Coverage, PluginError, Result};

// Referensi: Xie et al. (2022), Remote Sensing 14(15), 3833 (hal. 5, 9-10);
// Wang et al. (2025), Plants 14(11), 1677 (hal. 1-2, 6).
// Rumus FVC (%): (jumlah piksel vegetasi / total piksel) * 100.
/// Counts coverage over the whole mask, or only where `keep` is true (AOI). Pure.
pub fn calculate_coverage(mask: &BinaryMask, keep: Option<&[bool]>) -> Coverage {
    let (total, vegetation) = mask
        .data
        .iter()
        .enumerate()
        // Keep all pixels when no selector is provided; otherwise retain only true entries.
        .filter(|&(i, _)| keep.is_none_or(|selector| selector.get(i).copied().unwrap_or(false)))
        .fold((0usize, 0usize), |(tot, veg), (_, &flag)| {
            (tot + 1, veg + flag as usize)
        });
    Coverage {
        total_pixels: total,
        vegetation_pixels: vegetation,
        coverage_percentage: if total == 0 {
            0.0
        } else {
            (vegetation as f64 / total as f64) * 100.0
        },
    }
}

// Referensi: Xie et al. (2022), Remote Sensing 14(15), 3833 (hal. 9-10);
// Getzin et al. (2014), Remote Sensing 6(8), 6988-7004 (hal. 1, 3).
// Rumus luas fisik (m²): jumlah piksel * GSD².
/// Vegetation and total ground area in m²; both `None` without a GSD. Pure.
pub fn area_metrics(coverage: &Coverage, gsd_m: Option<f64>) -> (Option<f64>, Option<f64>) {
    match gsd_m {
        Some(gsd) if gsd > 0.0 => {
            let pixel_area = gsd * gsd;
            (
                Some(coverage.vegetation_pixels as f64 * pixel_area),
                Some(coverage.total_pixels as f64 * pixel_area),
            )
        }
        _ => (None, None),
    }
}

// Referensi: Martinez-Casasnovas et al. (2022), Agronomy 12(1), 102 (hal. 8, 13).
// Klasifikasi tutupan vegetasi ke 3 kelas zona manajemen (low, medium, high).
/// Low/medium/high classification from user thresholds. Pure Function.
#[allow(clippy::manual_range_contains)]
pub fn classify_coverage(
    coverage_percentage: f64,
    low_threshold: f64,
    medium_threshold: f64,
) -> Result<String> {
    if !(low_threshold >= 0.0 && low_threshold <= 100.0)
        || !(medium_threshold >= 0.0 && medium_threshold <= 100.0)
    {
        return Err(PluginError::Value(
            "coverage thresholds must be between 0 and 100".into(),
        ));
    }
    if low_threshold > medium_threshold {
        return Err(PluginError::Value(format!(
            "low_threshold ({low_threshold}) must not exceed medium_threshold ({medium_threshold})"
        )));
    }
    let class = if coverage_percentage <= low_threshold {
        "low"
    } else if coverage_percentage <= medium_threshold {
        "medium"
    } else {
        "high"
    };
    Ok(class.to_string())
}

/// GeoJSON style properties (fill hex, fill opacity, stroke hex) for a coverage class.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClassificationStyle {
    /// Fill colour.
    pub fill: &'static str,
    /// Fill opacity from 0 to 1.
    pub fill_opacity: f64,
    /// Outline colour.
    pub stroke: &'static str,
}

/// Maps coverage classification ("low", "medium", "high") to GeoJSON style properties. Pure.
pub fn classification_style(classification: &str) -> ClassificationStyle {
    match classification {
        "low" => ClassificationStyle {
            fill: "#ef4444",
            fill_opacity: 0.4,
            stroke: "#dc2626",
        },
        "medium" => ClassificationStyle {
            fill: "#f59e0b",
            fill_opacity: 0.4,
            stroke: "#d97706",
        },
        "high" => ClassificationStyle {
            fill: "#10b981",
            fill_opacity: 0.4,
            stroke: "#059669",
        },
        _ => ClassificationStyle {
            fill: "#9ca3af",
            fill_opacity: 0.4,
            stroke: "#6b7280",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_from(width: usize, height: usize, data: Vec<u8>) -> BinaryMask {
        BinaryMask {
            width,
            height,
            data,
        }
    }

    #[test]
    fn coverage_counts_and_percentage() {
        let mask = mask_from(4, 1, vec![1, 1, 0, 0]);
        let coverage = calculate_coverage(&mask, None);
        assert_eq!(coverage.total_pixels, 4);
        assert_eq!(coverage.vegetation_pixels, 2);
        assert!((coverage.coverage_percentage - 50.0).abs() < 1e-9);
    }

    #[test]
    fn coverage_respects_selector() {
        let mask = mask_from(4, 1, vec![1, 1, 0, 0]);
        let coverage = calculate_coverage(&mask, Some(&[true, false, true, false]));
        assert_eq!(coverage.total_pixels, 2);
        assert_eq!(coverage.vegetation_pixels, 1);
    }

    #[test]
    fn area_metrics_need_gsd() {
        let coverage = Coverage {
            total_pixels: 100,
            vegetation_pixels: 40,
            coverage_percentage: 40.0,
        };
        assert_eq!(area_metrics(&coverage, None), (None, None));
        let (veg, total) = area_metrics(&coverage, Some(0.5));
        assert_eq!((veg, total), (Some(10.0), Some(25.0)));
    }

    #[test]
    fn classification_boundaries_are_inclusive() {
        assert_eq!(classify_coverage(20.0, 20.0, 50.0).unwrap(), "low");
        assert_eq!(classify_coverage(20.1, 20.0, 50.0).unwrap(), "medium");
        assert_eq!(classify_coverage(50.0, 20.0, 50.0).unwrap(), "medium");
        assert_eq!(classify_coverage(50.1, 20.0, 50.0).unwrap(), "high");
        assert!(classify_coverage(10.0, 60.0, 40.0).is_err());
        assert!(classify_coverage(10.0, f64::NAN, 50.0).is_err());
        assert!(classify_coverage(10.0, 20.0, f64::NAN).is_err());
        assert!(classify_coverage(10.0, f64::NEG_INFINITY, 50.0).is_err());
        assert!(classify_coverage(10.0, 20.0, f64::INFINITY).is_err());
    }

    #[test]
    fn classification_style_maps_categories() {
        assert_eq!(
            classification_style("low"),
            ClassificationStyle {
                fill: "#ef4444",
                fill_opacity: 0.4,
                stroke: "#dc2626",
            }
        );
        assert_eq!(
            classification_style("medium"),
            ClassificationStyle {
                fill: "#f59e0b",
                fill_opacity: 0.4,
                stroke: "#d97706",
            }
        );
        assert_eq!(
            classification_style("high"),
            ClassificationStyle {
                fill: "#10b981",
                fill_opacity: 0.4,
                stroke: "#059669",
            }
        );
        assert_eq!(
            classification_style("unknown"),
            ClassificationStyle {
                fill: "#9ca3af",
                fill_opacity: 0.4,
                stroke: "#6b7280",
            }
        );
    }
}
