//! Pure functional core for Module 7 GUI review, validation, density recalculation,
//! GeoJSON generation, and export formatting. Zero I/O, zero mutation of inputs.
//!
//! REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
//! learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
//! <https://doi.org/10.1111/2041-210X.13472> (`docs/references/weinstein_2020_deepforest_python_package.pdf`)
//! REFERENCE: Gan, Wang & Iio (2023), Tree Crown Detection and Delineation in a Temperate
//! Deciduous Forest from UAV RGB Imagery Using Deep Learning Approaches (stand stem density
//! per hectare = N / A_m2 * 10_000), Remote Sensing 15(3):778,
//! <https://doi.org/10.3390/rs15030778> (`docs/references/gan_2023_uav_rgb_deepforest_tree_crown.pdf`)
//! REFERENCE: Liu et al. (2022), Accuracy Assessment of a UAV Direct Georeferencing Method
//! and Impact of the Configuration of Ground Control Points, Drones 6(2):30,
//! <https://doi.org/10.3390/drones6020030> (`docs/references/liu_2022_uav_direct_georeferencing_gsd.pdf`)

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::models::{
    GeoreferenceSnapshotDto, SaveTreeReviewRequest, SavedTreeReviewRecord, TreeBBox,
    TreeDetectionItem, TreeDetectionStatisticsDto, TreeGeoCoordinate, TreePluginOutputDoc,
};

pub const TREE_DETECTION_PLUGIN_ID: &str = "tree-detection-counting";
pub const MANUAL_PREFIX: &str = "manual-";
pub const SQUARE_METERS_PER_HECTARE: f64 = 10_000.0;
const METERS_PER_DEGREE_LAT: f64 = 111_320.0;
const DEFAULT_MANUAL_CROWN_AREA_M2: f64 = 16.0;

/// Exact Module 7 tree density formula: `N / area_m2` in `per_ha` or `per_m2`. Pure.
pub fn calculate_tree_density(tree_count: usize, area_m2: f64, unit: &str) -> Result<f64, String> {
    if !area_m2.is_finite() || area_m2 <= 0.0 {
        return Err(format!(
            "Cannot compute tree density for non-positive area ({area_m2} m²)"
        ));
    }
    let per_m2 = tree_count as f64 / area_m2;
    match unit {
        "per_ha" => Ok(per_m2 * SQUARE_METERS_PER_HECTARE),
        "per_m2" => Ok(per_m2),
        other => Err(format!(
            "Unsupported density unit '{other}' (expected 'per_ha' or 'per_m2')"
        )),
    }
}

/// Validates all user-editable fields in a manual review request before any write. Pure.
pub fn validate_review_request(request: &SaveTreeReviewRequest) -> Result<(), String> {
    if request.reviewer_id.trim().is_empty() {
        return Err("Reviewer ID is required to save manual corrections".to_string());
    }
    if let Some(ref unit) = request.density_unit {
        if unit != "per_ha" && unit != "per_m2" {
            return Err(format!(
                "Invalid density unit '{unit}' (expected 'per_ha' or 'per_m2')"
            ));
        }
    }
    for edit in &request.edited_detections {
        validate_tree_fields(
            &edit.detection_id,
            edit.confidence,
            edit.latitude,
            edit.longitude,
            edit.area_m2,
        )?;
    }
    for (idx, addition) in request.manual_additions.iter().enumerate() {
        let label = addition
            .detection_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("manual addition #{}", idx + 1));
        let area_m2 = addition.area_m2.unwrap_or(DEFAULT_MANUAL_CROWN_AREA_M2);
        validate_tree_fields(
            &label,
            addition.confidence,
            addition.latitude,
            addition.longitude,
            area_m2,
        )?;
    }
    Ok(())
}

fn validate_tree_fields(
    label: &str,
    confidence: f64,
    latitude: f64,
    longitude: f64,
    area_m2: f64,
) -> Result<(), String> {
    if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
        return Err(format!(
            "Confidence for '{label}' must be between 0.0 and 1.0 (got {confidence})"
        ));
    }
    if !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
        return Err(format!(
            "Latitude for '{label}' must be between -90 and 90 (got {latitude})"
        ));
    }
    if !longitude.is_finite() || !(-180.0..=180.0).contains(&longitude) {
        return Err(format!(
            "Longitude for '{label}' must be between -180 and 180 (got {longitude})"
        ));
    }
    if !area_m2.is_finite() || area_m2 <= 0.0 || area_m2 > 100_000.0 {
        return Err(format!(
            "Crown area for '{label}' must be positive and finite (got {area_m2} m²)"
        ));
    }
    Ok(())
}

/// Inverse nadir projection (WGS84 -> pixel `(x, y)`), mirroring `plugins/tree_detection/src/location.rs`. Pure.
pub fn geo_to_pixel(coord: TreeGeoCoordinate, georef: &GeoreferenceSnapshotDto) -> (f64, f64) {
    let meters_per_deg_lon = METERS_PER_DEGREE_LAT * georef.center.latitude.to_radians().cos();
    let north_m = (coord.latitude - georef.center.latitude) * METERS_PER_DEGREE_LAT;
    let east_m = (coord.longitude - georef.center.longitude) * meters_per_deg_lon;
    let (sin, cos) = georef.rotation_deg.to_radians().sin_cos();
    let right_m = east_m * cos - north_m * sin;
    let up_m = east_m * sin + north_m * cos;
    (
        f64::from(georef.width_px) / 2.0 + right_m / georef.gsd_m,
        f64::from(georef.height_px) / 2.0 - up_m / georef.gsd_m,
    )
}

/// Derives a square pixel bounding box around a geographic center from its crown area. Pure.
pub fn bbox_for_geo_crown(
    center: TreeGeoCoordinate,
    area_m2: f64,
    georef: Option<&GeoreferenceSnapshotDto>,
) -> TreeBBox {
    match georef {
        Some(g) if g.gsd_m > 0.0 => {
            let (cx, cy) = geo_to_pixel(center, g);
            let half_side_px = (area_m2.sqrt() / g.gsd_m / 2.0).max(4.0);
            TreeBBox {
                x_min: (cx - half_side_px).max(0.0),
                y_min: (cy - half_side_px).max(0.0),
                x_max: (cx + half_side_px).min(f64::from(g.width_px)),
                y_max: (cy + half_side_px).min(f64::from(g.height_px)),
            }
        }
        _ => TreeBBox {
            x_min: 0.0,
            y_min: 0.0,
            x_max: 0.0,
            y_max: 0.0,
        },
    }
}

/// Builds RFC 7946 GeoJSON FeatureCollection for the `tree_points` artifact. Pure.
pub fn build_tree_points_geojson(detections: &[TreeDetectionItem]) -> Value {
    let features: Vec<Value> = detections
        .iter()
        .map(|tree| {
            let is_manual = tree.detection_id.starts_with(MANUAL_PREFIX);
            let marker_color = if is_manual { "#0066cc" } else { "#1a7f37" };
            json!({
                "type": "Feature",
                "id": tree.detection_id,
                "geometry": {
                    "type": "Point",
                    "coordinates": [tree.center.longitude, tree.center.latitude],
                },
                "properties": {
                    "detection_id": tree.detection_id,
                    "confidence": tree.confidence,
                    "area_m2": tree.area_m2,
                    "bbox_px": [tree.bbox.x_min, tree.bbox.y_min, tree.bbox.x_max, tree.bbox.y_max],
                    "source": if is_manual { "manual_review" } else { "model" },
                    "marker-color": marker_color,
                }
            })
        })
        .collect();
    json!({
        "type": "FeatureCollection",
        "features": features,
    })
}

fn ensure_manual_id(raw: Option<&str>, existing: &HashSet<String>, next_seq: &mut usize) -> String {
    if let Some(candidate) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        let prefixed = if candidate.starts_with(MANUAL_PREFIX) {
            candidate.to_string()
        } else {
            format!("{MANUAL_PREFIX}{candidate}")
        };
        if !existing.contains(&prefixed) {
            return prefixed;
        }
    }
    loop {
        *next_seq += 1;
        let id = format!("{MANUAL_PREFIX}{:04}", *next_seq);
        if !existing.contains(&id) {
            return id;
        }
    }
}

/// Pure result of applying a manual review to an existing `TreePluginOutputDoc`.
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedReviewOutcome {
    pub updated_output: TreePluginOutputDoc,
    pub updated_geojson: Value,
    pub updated_metrics: Value,
    pub review_record: SavedTreeReviewRecord,
    pub removed_count: usize,
    pub edited_count: usize,
    pub added_count: usize,
}

/// Applies GUI manual review corrections (deletions, edits, manual additions, density unit)
/// to a `TreePluginOutputDoc` and deterministically recomputes counts, average confidence,
/// tree density, GeoJSON, and metrics. Pure.
pub fn apply_gui_review(
    original: &TreePluginOutputDoc,
    request: &SaveTreeReviewRequest,
    reviewed_at_utc: &str,
) -> Result<AppliedReviewOutcome, String> {
    validate_review_request(request)?;

    let remove_set: HashSet<&str> = request
        .remove_detection_ids
        .iter()
        .map(String::as_str)
        .collect();
    let edit_map: HashMap<&str, _> = request
        .edited_detections
        .iter()
        .map(|e| (e.detection_id.as_str(), e))
        .collect();

    let georef = original.metadata.georeference.as_ref();
    let mut removed_ids = Vec::new();
    let mut edited_ids = Vec::new();
    let mut kept_detections = Vec::with_capacity(original.detections.len());

    for item in &original.detections {
        if remove_set.contains(item.detection_id.as_str()) {
            removed_ids.push(item.detection_id.clone());
            continue;
        }
        if let Some(patch) = edit_map.get(item.detection_id.as_str()) {
            let new_center = TreeGeoCoordinate {
                latitude: patch.latitude,
                longitude: patch.longitude,
            };
            let coords_or_area_changed = (new_center.latitude - item.center.latitude).abs() > 1e-9
                || (new_center.longitude - item.center.longitude).abs() > 1e-9
                || (patch.area_m2 - item.area_m2).abs() > 1e-6;
            let bbox = if coords_or_area_changed && georef.is_some() {
                bbox_for_geo_crown(new_center, patch.area_m2, georef)
            } else {
                item.bbox
            };
            edited_ids.push(item.detection_id.clone());
            kept_detections.push(TreeDetectionItem {
                detection_id: item.detection_id.clone(),
                bbox,
                confidence: (patch.confidence * 1000.0).round() / 1000.0,
                center: new_center,
                area_m2: (patch.area_m2 * 100.0).round() / 100.0,
            });
        } else {
            kept_detections.push(item.clone());
        }
    }

    let mut used_ids: HashSet<String> = kept_detections
        .iter()
        .map(|d| d.detection_id.clone())
        .collect();
    let mut next_manual_seq = used_ids
        .iter()
        .filter(|id| id.starts_with(MANUAL_PREFIX))
        .count();
    let mut added_ids = Vec::with_capacity(request.manual_additions.len());

    for addition in &request.manual_additions {
        let id = ensure_manual_id(
            addition.detection_id.as_deref(),
            &used_ids,
            &mut next_manual_seq,
        );
        used_ids.insert(id.clone());
        added_ids.push(id.clone());
        let center = TreeGeoCoordinate {
            latitude: addition.latitude,
            longitude: addition.longitude,
        };
        let area_m2 = addition.area_m2.unwrap_or(DEFAULT_MANUAL_CROWN_AREA_M2);
        kept_detections.push(TreeDetectionItem {
            detection_id: id,
            bbox: bbox_for_geo_crown(center, area_m2, georef),
            confidence: (addition.confidence * 1000.0).round() / 1000.0,
            center,
            area_m2: (area_m2 * 100.0).round() / 100.0,
        });
    }

    let total_trees = kept_detections.len();
    let avg_confidence = if total_trees == 0 {
        0.0
    } else {
        kept_detections.iter().map(|d| d.confidence).sum::<f64>() / total_trees as f64
    };
    let density_unit = request
        .density_unit
        .clone()
        .unwrap_or_else(|| original.statistics.density_unit.clone());
    let area_m2 = original.statistics.area_m2;
    let density_value = calculate_tree_density(total_trees, area_m2, &density_unit)?;

    let updated_geojson = build_tree_points_geojson(&kept_detections);
    let updated_stats = TreeDetectionStatisticsDto {
        total_trees,
        avg_confidence,
        counted_at: reviewed_at_utc.to_string(),
        density_value,
        density_unit: density_unit.clone(),
        area_m2,
        removed_low_confidence: original.statistics.removed_low_confidence,
        threshold_used: original.statistics.threshold_used,
        plot_id: original.statistics.plot_id.clone(),
        trees_outside_area: original.statistics.trees_outside_area,
    };

    let updated_output = TreePluginOutputDoc {
        status: original.status.clone(),
        detections: kept_detections,
        statistics: updated_stats.clone(),
        geojson: updated_geojson.to_string(),
        metadata: original.metadata.clone(),
    };

    let execution_status = if original.status == "partial" {
        "warning"
    } else {
        "success"
    };
    let mut metrics = Map::new();
    metrics.insert("tree_count".into(), json!(updated_stats.total_trees));
    metrics.insert("avg_confidence".into(), json!(updated_stats.avg_confidence));
    metrics.insert(
        "removed_low_confidence".into(),
        json!(updated_stats.removed_low_confidence),
    );
    metrics.insert(
        "trees_outside_aoi".into(),
        json!(updated_stats.trees_outside_area),
    );
    metrics.insert("analysis_area_m2".into(), json!(updated_stats.area_m2));
    metrics.insert("tree_density".into(), json!(updated_stats.density_value));
    metrics.insert("tree_density_unit".into(), json!(density_unit));
    metrics.insert("execution_status".into(), json!(execution_status));
    metrics.insert("model_name".into(), json!(original.metadata.model_name));
    metrics.insert(
        "confidence_threshold".into(),
        json!(updated_stats.threshold_used),
    );
    metrics.insert("execution_device".into(), json!(original.metadata.device));
    metrics.insert(
        "device_name".into(),
        json!(if original.metadata.device_name.is_empty() {
            original.metadata.device.clone()
        } else {
            original.metadata.device_name.clone()
        }),
    );
    metrics.insert(
        "mixed_precision".into(),
        json!(original.metadata.mixed_precision),
    );
    metrics.insert("model_cache_hit".into(), json!(original.metadata.cache_hit));
    metrics.insert(
        "preprocess_time_ms".into(),
        json!(original.metadata.timings.preprocess_time_ms),
    );
    metrics.insert(
        "model_load_time_ms".into(),
        json!(original.metadata.timings.model_load_time_ms),
    );
    metrics.insert(
        "inference_time_ms".into(),
        json!(original.metadata.timings.inference_time_ms),
    );
    metrics.insert(
        "postprocess_time_ms".into(),
        json!(original.metadata.timings.postprocess_time_ms),
    );
    metrics.insert("reviewed_manually".into(), json!(true));

    let review_record = SavedTreeReviewRecord {
        reviewer_id: request.reviewer_id.trim().to_string(),
        reviewed_at: reviewed_at_utc.to_string(),
        note: request
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        removed_ids: removed_ids.clone(),
        edited_ids: edited_ids.clone(),
        added_ids: added_ids.clone(),
    };

    Ok(AppliedReviewOutcome {
        updated_output,
        updated_geojson,
        updated_metrics: Value::Object(metrics),
        review_record,
        removed_count: removed_ids.len(),
        edited_count: edited_ids.len(),
        added_count: added_ids.len(),
    })
}

/// Formats detections + summary metadata as RFC 4180 CSV. Pure.
pub fn format_detections_csv(doc: &TreePluginOutputDoc) -> String {
    let mut lines = Vec::with_capacity(doc.detections.len() + 1);
    lines.push(
        "detection_id,source,confidence,latitude,longitude,area_m2,bbox_xmin,bbox_ymin,bbox_xmax,bbox_ymax,image_id,model_name,density_value,density_unit"
            .to_string(),
    );
    for tree in &doc.detections {
        let source = if tree.detection_id.starts_with(MANUAL_PREFIX) {
            "manual"
        } else {
            "model"
        };
        lines.push(format!(
            "{},{},{:.4},{:.7},{:.7},{:.2},{:.2},{:.2},{:.2},{:.2},{},{},{:.4},{}",
            csv_escape(&tree.detection_id),
            source,
            tree.confidence,
            tree.center.latitude,
            tree.center.longitude,
            tree.area_m2,
            tree.bbox.x_min,
            tree.bbox.y_min,
            tree.bbox.x_max,
            tree.bbox.y_max,
            csv_escape(&doc.metadata.image_id),
            csv_escape(&doc.metadata.model_name),
            doc.statistics.density_value,
            csv_escape(&doc.statistics.density_unit),
        ));
    }
    lines.join("\n") + "\n"
}

fn csv_escape(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_07::models::{
        ExecutionTimingsDto, ManualTreeAddition, TreeDetectionMetadataDto, TreeEditPatch,
    };

    fn sample_output() -> TreePluginOutputDoc {
        TreePluginOutputDoc {
            status: "success".to_string(),
            detections: vec![
                TreeDetectionItem {
                    detection_id: "IMG-deepforest-0001".to_string(),
                    bbox: TreeBBox {
                        x_min: 10.0,
                        y_min: 10.0,
                        x_max: 50.0,
                        y_max: 50.0,
                    },
                    confidence: 0.90,
                    center: TreeGeoCoordinate {
                        latitude: -1.2444,
                        longitude: 116.8534,
                    },
                    area_m2: 16.0,
                },
                TreeDetectionItem {
                    detection_id: "IMG-deepforest-0002".to_string(),
                    bbox: TreeBBox {
                        x_min: 100.0,
                        y_min: 100.0,
                        x_max: 140.0,
                        y_max: 140.0,
                    },
                    confidence: 0.50,
                    center: TreeGeoCoordinate {
                        latitude: -1.2446,
                        longitude: 116.8536,
                    },
                    area_m2: 16.0,
                },
            ],
            statistics: TreeDetectionStatisticsDto {
                total_trees: 2,
                avg_confidence: 0.70,
                counted_at: "2026-12-12T00:00:00Z".to_string(),
                density_value: 20.0,
                density_unit: "per_ha".to_string(),
                area_m2: 1000.0,
                removed_low_confidence: 1,
                threshold_used: 0.20,
                plot_id: None,
                trees_outside_area: 0,
            },
            geojson: String::new(),
            metadata: TreeDetectionMetadataDto {
                plugin_version: "1.1.0".to_string(),
                model_name: "deepforest".to_string(),
                model_version: Some("weecology/deepforest-tree@main".to_string()),
                executed_at: "2026-12-12T00:00:00Z".to_string(),
                device: "cuda".to_string(),
                device_name: "NVIDIA GeForce RTX 2050".to_string(),
                cuda_available: true,
                mixed_precision: true,
                cache_hit: true,
                cache_dir: None,
                fallback_reason: None,
                image_id: "IMG".to_string(),
                project_id: "S1".to_string(),
                processing_time_s: 2.5,
                timings: ExecutionTimingsDto::default(),
                georeference: Some(GeoreferenceSnapshotDto {
                    center: TreeGeoCoordinate {
                        latitude: -1.2445,
                        longitude: 116.8535,
                    },
                    gsd_m: 0.1,
                    width_px: 400,
                    height_px: 400,
                    rotation_deg: 0.0,
                }),
                source_image_path: None,
                warnings: Vec::new(),
            },
        }
    }

    #[test]
    fn density_formula_matches_module_7_definition() {
        assert!((calculate_tree_density(45, 1600.0, "per_ha").unwrap() - 281.25).abs() < 1e-9);
        assert!((calculate_tree_density(45, 1600.0, "per_m2").unwrap() - 0.028125).abs() < 1e-9);
        assert!(calculate_tree_density(10, 0.0, "per_ha").is_err());
        assert!(calculate_tree_density(10, 100.0, "per_km2").is_err());
    }

    #[test]
    fn gui_review_removes_edits_adds_and_recalculates_density() {
        let original = sample_output();
        let req = SaveTreeReviewRequest {
            image_id: "img1".to_string(),
            session_id: Some("s1".to_string()),
            execution_id: "exec_1".to_string(),
            plugin_output_path: "/tmp/out.json".to_string(),
            tree_points_path: None,
            overlay_path: None,
            bounds: None,
            density_unit: Some("per_ha".to_string()),
            remove_detection_ids: vec!["IMG-deepforest-0002".to_string()],
            edited_detections: vec![TreeEditPatch {
                detection_id: "IMG-deepforest-0001".to_string(),
                confidence: 0.80,
                latitude: -1.24445,
                longitude: 116.85345,
                area_m2: 20.0,
            }],
            manual_additions: vec![ManualTreeAddition {
                detection_id: None,
                latitude: -1.2445,
                longitude: 116.8535,
                confidence: 1.0,
                area_m2: Some(18.0),
            }],
            reviewer_id: "analyst-1".to_string(),
            note: Some("Removed shadow false positive and added missed crown".to_string()),
        };

        let outcome = apply_gui_review(&original, &req, "2026-12-12T12:00:00Z").unwrap();
        assert_eq!(outcome.removed_count, 1);
        assert_eq!(outcome.edited_count, 1);
        assert_eq!(outcome.added_count, 1);
        assert_eq!(outcome.updated_output.statistics.total_trees, 2);
        assert!((outcome.updated_output.statistics.avg_confidence - 0.90).abs() < 1e-9);
        assert!((outcome.updated_output.statistics.density_value - 20.0).abs() < 1e-9);
        assert!(outcome.updated_output.detections[1]
            .detection_id
            .starts_with(MANUAL_PREFIX));
        assert_eq!(outcome.updated_metrics["tree_count"], 2);
        assert_eq!(outcome.updated_metrics["reviewed_manually"], true);
    }

    #[test]
    fn validation_rejects_out_of_range_values() {
        let mut req = SaveTreeReviewRequest {
            image_id: "img1".into(),
            session_id: None,
            execution_id: "exec_1".into(),
            plugin_output_path: "/tmp/out.json".into(),
            tree_points_path: None,
            overlay_path: None,
            bounds: None,
            density_unit: None,
            remove_detection_ids: vec![],
            edited_detections: vec![TreeEditPatch {
                detection_id: "id1".into(),
                confidence: 1.5,
                latitude: 0.0,
                longitude: 0.0,
                area_m2: 10.0,
            }],
            manual_additions: vec![],
            reviewer_id: "analyst".into(),
            note: None,
        };
        assert!(validate_review_request(&req).is_err());
        req.edited_detections[0].confidence = 0.7;
        req.edited_detections[0].latitude = 95.0;
        assert!(validate_review_request(&req).is_err());
        req.edited_detections[0].latitude = 0.0;
        req.reviewer_id = "   ".into();
        assert!(validate_review_request(&req).is_err());
    }

    #[test]
    fn csv_export_contains_header_and_rows() {
        let csv = format_detections_csv(&sample_output());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("detection_id,source,confidence"));
        assert!(lines[1].contains("IMG-deepforest-0001,model,0.9000"));
    }
}
