//! Features 2 (Counting), 3 (Confidence Filtering) and 6 (Density), and
//! [`analyze`], which composes them with Features 4, 5, 7 and 8 on the
//! detector's output. All pure: the clock and plugin version come in as
//! arguments.
//!
//! REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
//! learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
//! <https://doi.org/10.1111/2041-210X.13472> (`docs/references/weinstein_2020_deepforest_python_package.pdf`)
//! REFERENCE: Gan, Wang & Iio (2023), Tree Crown Detection and Delineation in a Temperate
//! Deciduous Forest from UAV RGB Imagery Using Deep Learning Approaches (UAV RGB tree
//! crown counting and stand density per hectare), Remote Sensing 15(3):778,
//! <https://doi.org/10.3390/rs15030778> (`docs/references/gan_2023_uav_rgb_deepforest_tree_crown.pdf`)
//! REFERENCE: Zheng et al. (2023), A Review of Individual Tree Crown Detection and
//! Delineation from Optical Remote Sensing Images, arXiv:2310.13481
//! (docs/references/zheng_2023_itcd_optical_remote_sensing_review.pdf)

use serde::Serialize;

use crate::bridge::BridgeTelemetry;
use crate::detection::DetectionOutput;
use crate::error::{PluginError, Result};
use crate::geometry::{contains, count_in_polygons, polygon_area_m2, AreaCount};
use crate::location::locate;
use crate::model::{DensityUnit, Detection, Detector, LocatedTree};
use crate::output::{
    build_plugin_output, ExecutionTimings, GeoreferenceSnapshot, PluginOutput, RunMetadata,
};
use crate::payload::RunRequest;
use crate::review::{apply_review, ReviewCorrections};

const SQUARE_METERS_PER_HECTARE: f64 = 10_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeCount {
    pub total_trees: usize,
    pub avg_confidence: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Filtered {
    pub kept: Vec<Detection>,
    pub removed_count: usize,
    pub threshold_used: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Density {
    pub value: f64,
    pub unit: DensityUnit,
    pub area_m2: f64,
}

/// Feature 2. No trees gives zero, not an error.
pub fn count_trees(trees: &[LocatedTree]) -> TreeCount {
    let total_trees = trees.len();
    let confidence_sum: f64 = trees.iter().map(|t| t.detection.confidence).sum();
    TreeCount {
        total_trees,
        avg_confidence: if total_trees == 0 {
            0.0
        } else {
            confidence_sum / total_trees as f64
        },
    }
}

/// Feature 3. Keep detections with `confidence >= threshold`. The threshold
/// range (0-1) is checked when the payload is parsed.
pub fn filter_by_confidence(detections: Vec<Detection>, threshold: f64) -> Filtered {
    let total = detections.len();
    let kept: Vec<Detection> = detections
        .into_iter()
        .filter(|d| d.confidence >= threshold)
        .collect();
    Filtered {
        removed_count: total - kept.len(),
        kept,
        threshold_used: threshold,
    }
}

/// Feature 6. Trees per m² or per hectare.
pub fn calculate_tree_density(
    tree_count: usize,
    area_m2: f64,
    unit: DensityUnit,
) -> Result<Density> {
    if area_m2 <= 0.0 {
        return Err(PluginError::ZeroArea(area_m2));
    }
    let per_m2 = tree_count as f64 / area_m2;
    let value = match unit {
        DensityUnit::PerHa => per_m2 * SQUARE_METERS_PER_HECTARE,
        DensityUnit::PerM2 => per_m2,
    };
    Ok(Density {
        value,
        unit,
        area_m2,
    })
}

/// Trees that count, the AOI tally (when there is an AOI) and the analysed area.
fn within_aoi(
    request: &RunRequest,
    located: Vec<LocatedTree>,
) -> (Vec<LocatedTree>, Option<AreaCount>, f64) {
    match &request.aoi {
        Some(polygons) => {
            let centers: Vec<_> = located.iter().map(|t| t.center).collect();
            let area_count = count_in_polygons(&centers, polygons, "aoi".to_string());
            let inside = located
                .into_iter()
                .filter(|t| contains(polygons, t.center))
                .collect();
            (inside, Some(area_count), polygon_area_m2(polygons))
        }
        None => {
            let g = &request.georef;
            let footprint_m2 = f64::from(g.width_px) * f64::from(g.height_px) * g.gsd_m.powi(2);
            (located, None, footprint_m2)
        }
    }
}

/// Run Features 2-6 and 8 on the detector's output (CPU default telemetry).
pub fn analyze(
    request: &RunRequest,
    detection: DetectionOutput,
    counted_at: &str,
    plugin_version: &str,
    processing_time_s: f64,
) -> Result<PluginOutput> {
    analyze_with_context(
        request,
        detection,
        counted_at,
        plugin_version,
        processing_time_s,
        &BridgeTelemetry::default(),
        ExecutionTimings::default(),
        None,
    )
}

/// Run Features 2-8 on the detector's output with real hardware telemetry,
/// measured stage timings, and optional manual review corrections.
#[allow(clippy::too_many_arguments)]
pub fn analyze_with_context(
    request: &RunRequest,
    detection: DetectionOutput,
    counted_at: &str,
    plugin_version: &str,
    processing_time_s: f64,
    telemetry: &BridgeTelemetry,
    timings: ExecutionTimings,
    review: Option<ReviewCorrections>,
) -> Result<PluginOutput> {
    let filtered = filter_by_confidence(
        detection.detections,
        request.parameters.confidence_threshold,
    );
    let reviewed = match review {
        Some(corrections) => apply_review(filtered.kept.clone(), corrections).final_detections,
        None => filtered.kept.clone(),
    };
    let located = reviewed
        .into_iter()
        .map(|d| locate(d, &request.georef))
        .collect();
    let (counted, area_count, area_m2) = within_aoi(request, located);

    let warnings = (detection.model_name == Detector::Stub.name())
        .then(|| "'stub' detector used: results are placeholders, not real detections".to_string())
        .into_iter()
        .collect();
    let metadata = RunMetadata {
        plugin_version: plugin_version.to_string(),
        model_name: detection.model_name.to_string(),
        model_version: telemetry.model_version.clone(),
        executed_at: counted_at.to_string(),
        device: telemetry.device.clone(),
        device_name: telemetry.device_name.clone(),
        cuda_available: telemetry.cuda_available,
        mixed_precision: telemetry.mixed_precision,
        cache_hit: telemetry.cache_hit,
        cache_dir: telemetry.cache_dir.clone(),
        fallback_reason: telemetry.fallback_reason.clone(),
        image_id: request.image_id.clone(),
        project_id: request.project_id.clone(),
        processing_time_s,
        timings,
        georeference: Some(GeoreferenceSnapshot::from(&request.georef)),
        source_image_path: Some(request.image_path.clone()),
        warnings,
    };

    Ok(build_plugin_output(
        count_trees(&counted),
        calculate_tree_density(counted.len(), area_m2, request.parameters.density_unit)?,
        counted,
        &filtered,
        area_count.as_ref(),
        metadata,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::parse_polygons;
    use crate::model::{BBox, GeoCoordinate, ImageGeoreference};
    use crate::output::PluginStatus;
    use crate::payload::RunParameters;
    use serde_json::json;

    const NOW: &str = "2026-09-21T09:00:00+00:00";

    fn detection(id: &str, confidence: f64, x: f64, y: f64) -> Detection {
        Detection {
            detection_id: id.into(),
            bbox: BBox {
                x_min: x,
                y_min: y,
                x_max: x + 20.0,
                y_max: y + 20.0,
            },
            confidence,
        }
    }

    fn request(aoi: Option<serde_json::Value>) -> RunRequest {
        RunRequest {
            execution_id: "exec_1".into(),
            output_dir: String::new(),
            image_path: "DJI_0042.JPG".into(),
            image_id: "DJI_0042".into(),
            project_id: "session_1".into(),
            parameters: RunParameters::default(),
            georef: ImageGeoreference {
                center: GeoCoordinate {
                    latitude: -1.2445,
                    longitude: 116.8535,
                },
                gsd_m: 0.027,
                width_px: 4000,
                height_px: 3000,
                rotation_deg: 0.0,
            },
            aoi: aoi.map(|geometry| parse_polygons(&geometry).unwrap()),
        }
    }

    fn detector_output(model_name: &'static str) -> DetectionOutput {
        DetectionOutput {
            detections: vec![
                detection("a", 0.9, 1990.0, 1490.0),
                detection("b", 0.8, 2100.0, 1500.0),
                detection("c", 0.1, 100.0, 100.0),
            ],
            model_name,
        }
    }

    #[test]
    fn counts_and_averages() {
        let output = analyze(
            &request(None),
            detector_output("deepforest"),
            NOW,
            "1.1.0",
            1.0,
        )
        .unwrap();
        assert_eq!(output.status, PluginStatus::Success);
        assert_eq!(output.statistics.total_trees, 2);
        assert!((output.statistics.avg_confidence - 0.85).abs() < 1e-12);
        assert_eq!(output.statistics.removed_low_confidence, 1);
    }

    #[test]
    fn aoi_limits_counting_and_area() {
        // A ~44 m square around the image center: the two central trees are inside it.
        let aoi = json!({"type": "Polygon", "coordinates": [[
            [116.8533, -1.2443], [116.8537, -1.2443], [116.8537, -1.2447], [116.8533, -1.2447], [116.8533, -1.2443]
        ]]});
        let output = analyze(
            &request(Some(aoi)),
            detector_output("deepforest"),
            NOW,
            "1.1.0",
            1.0,
        )
        .unwrap();
        assert_eq!(output.statistics.plot_id.as_deref(), Some("aoi"));
        assert_eq!(output.statistics.total_trees, 2);
        assert_eq!(output.statistics.trees_outside_area, 0);
        assert!(output.statistics.area_m2 < 4000.0 * 3000.0 * 0.027 * 0.027);
    }

    #[test]
    fn stub_detector_is_a_partial_result() {
        let empty = DetectionOutput {
            detections: Vec::new(),
            model_name: "stub",
        };
        let output = analyze(&request(None), empty, NOW, "1.1.0", 0.0).unwrap();
        assert_eq!(output.status, PluginStatus::Partial);
        assert_eq!(output.statistics.total_trees, 0);
        assert_eq!(output.metadata.warnings.len(), 1);
    }

    #[test]
    fn filter_keeps_detections_at_or_above_threshold() {
        let filtered = filter_by_confidence(
            vec![
                detection("a", 0.4, 0.0, 0.0),
                detection("b", 0.5, 0.0, 0.0),
                detection("c", 0.9, 0.0, 0.0),
            ],
            0.5,
        );
        let ids: Vec<_> = filtered
            .kept
            .iter()
            .map(|d| d.detection_id.as_str())
            .collect();
        assert_eq!(ids, ["b", "c"]);
        assert_eq!(filtered.removed_count, 1);
    }

    #[test]
    fn density_per_hectare_and_per_m2() {
        assert_eq!(
            calculate_tree_density(50, 20_000.0, DensityUnit::PerHa)
                .unwrap()
                .value,
            25.0
        );
        assert_eq!(
            calculate_tree_density(50, 20_000.0, DensityUnit::PerM2)
                .unwrap()
                .value,
            0.0025
        );
        assert_eq!(
            calculate_tree_density(5, 0.0, DensityUnit::PerHa),
            Err(PluginError::ZeroArea(0.0))
        );
    }

    #[test]
    fn no_trees_counts_zero() {
        assert_eq!(
            count_trees(&[]),
            TreeCount {
                total_trees: 0,
                avg_confidence: 0.0
            }
        );
    }
}
