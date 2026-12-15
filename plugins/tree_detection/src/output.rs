//! Feature 8 - Plugin-Compatible Output: the `plugin_output` document and the
//! platform's `execution_result` shape. Pure.

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::analysis::{Density, Filtered, TreeCount};
use crate::geometry::AreaCount;
use crate::location::tree_points_geojson;
use crate::model::{DensityUnit, LocatedTree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginStatus {
    Success,
    /// Finished, with warnings (e.g. the stub detector).
    Partial,
}

impl PluginStatus {
    /// Name in `execution_result.schema.yaml`.
    fn execution_status(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Partial => "warning",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Statistics {
    pub total_trees: usize,
    pub avg_confidence: f64,
    pub counted_at: String,
    pub density_value: f64,
    pub density_unit: DensityUnit,
    pub area_m2: f64,
    pub removed_low_confidence: usize,
    pub threshold_used: f64,
    pub plot_id: Option<String>,
    pub trees_outside_area: usize,
    pub reviewed_removed: usize,
    pub reviewed_added: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunMetadata {
    pub plugin_version: String,
    pub model_name: String,
    pub model_version: Option<String>,
    pub executed_at: String,
    pub device: String,
    pub image_id: String,
    pub project_id: String,
    pub processing_time_s: f64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PluginOutput {
    pub status: PluginStatus,
    pub detections: Vec<LocatedTree>,
    pub statistics: Statistics,
    /// The `tree_points` FeatureCollection, as a JSON string.
    pub geojson: String,
    pub metadata: RunMetadata,
}

/// An artifact file the run wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Artifact {
    pub key: &'static str,
    pub file_path: String,
    pub format: &'static str,
    /// `[min_lon, min_lat, max_lon, max_lat]` for raster overlays.
    pub bounds: Option<[f64; 4]>,
}

/// Combine every feature's result. Status is `partial` when there are warnings.
pub fn build_plugin_output(
    count: TreeCount,
    density: Density,
    trees: Vec<LocatedTree>,
    filtered: &Filtered,
    area_count: Option<&AreaCount>,
    (reviewed_removed, reviewed_added): (usize, usize),
    metadata: RunMetadata,
) -> PluginOutput {
    PluginOutput {
        status: if metadata.warnings.is_empty() {
            PluginStatus::Success
        } else {
            PluginStatus::Partial
        },
        geojson: tree_points_geojson(&trees).to_string(),
        detections: trees,
        statistics: Statistics {
            total_trees: count.total_trees,
            avg_confidence: count.avg_confidence,
            counted_at: metadata.executed_at.clone(),
            density_value: density.value,
            density_unit: density.unit,
            area_m2: density.area_m2,
            removed_low_confidence: filtered.removed_count,
            threshold_used: filtered.threshold_used,
            plot_id: area_count.map(|a| a.plot_id.clone()),
            trees_outside_area: area_count.map_or(0, |a| a.outside_count),
            reviewed_removed,
            reviewed_added,
        },
        metadata,
    }
}

fn artifact_entry(artifact: &Artifact) -> Value {
    match artifact.bounds {
        Some(bounds) => json!({
            "file_path": artifact.file_path,
            "format": artifact.format,
            "bounds": bounds,
        }),
        None => json!({
            "file_path": artifact.file_path,
            "format": artifact.format,
        }),
    }
}

/// The `execution_result` document Module 2 reads.
pub fn execution_result(
    output: &PluginOutput,
    execution_id: &str,
    execution_time_ms: u64,
    artifacts: &[Artifact],
) -> Value {
    let stats = &output.statistics;
    let warnings = &output.metadata.warnings;
    let artifacts: Map<String, Value> = artifacts
        .iter()
        .map(|artifact| (artifact.key.to_string(), artifact_entry(artifact)))
        .collect();
    let status = output.status.execution_status();
    json!({
        "execution_id": execution_id,
        "status": status,
        "execution_time_ms": execution_time_ms,
        "metrics": {
            "tree_count": stats.total_trees,
            "avg_confidence": stats.avg_confidence,
            "removed_low_confidence": stats.removed_low_confidence,
            "trees_outside_aoi": stats.trees_outside_area,
            "analysis_area_m2": stats.area_m2,
            "tree_density": stats.density_value,
            "tree_density_unit": stats.density_unit,
            "execution_status": status,
            "model_name": output.metadata.model_name,
            "device": output.metadata.device,
            "confidence_threshold": stats.threshold_used,
            "reviewed_removed": stats.reviewed_removed,
            "reviewed_added": stats.reviewed_added,
        },
        "artifacts": artifacts,
        "error": (!warnings.is_empty()).then(|| warnings.join("; ")),
    })
}

pub fn failure_result(execution_id: &str, execution_time_ms: u64, error: &str) -> Value {
    json!({
        "execution_id": execution_id,
        "status": "failure",
        "execution_time_ms": execution_time_ms,
        "metrics": {},
        "artifacts": {},
        "error": error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(warnings: Vec<String>) -> PluginOutput {
        let metadata = RunMetadata {
            plugin_version: "1.1.0".into(),
            model_name: "deepforest".into(),
            model_version: None,
            executed_at: "2026-09-21T09:00:00+00:00".into(),
            device: "cpu".into(),
            image_id: "img".into(),
            project_id: "p".into(),
            processing_time_s: 1.0,
            warnings,
        };
        build_plugin_output(
            TreeCount {
                total_trees: 0,
                avg_confidence: 0.0,
            },
            Density {
                value: 0.0,
                unit: DensityUnit::PerHa,
                area_m2: 100.0,
            },
            Vec::new(),
            &Filtered {
                kept: Vec::new(),
                removed_count: 2,
                threshold_used: 0.2,
            },
            None,
            (0, 0),
            metadata,
        )
    }

    #[test]
    fn result_carries_metrics_artifacts_and_bounds() {
        let artifacts = [
            Artifact {
                key: "detection_overlay",
                file_path: "/o.png".into(),
                format: "image/png",
                bounds: Some([1.0, 2.0, 3.0, 4.0]),
            },
            Artifact {
                key: "tree_points",
                file_path: "/t.geojson".into(),
                format: "application/geo+json",
                bounds: None,
            },
        ];
        let result = execution_result(&output(Vec::new()), "exec_1", 10, &artifacts);
        assert_eq!(result["status"], "success");
        assert_eq!(result["metrics"]["removed_low_confidence"], 2);
        assert_eq!(result["metrics"]["tree_density_unit"], "per_ha");
        assert_eq!(result["metrics"]["execution_status"], "success");
        assert_eq!(result["metrics"]["model_name"], "deepforest");
        assert_eq!(result["metrics"]["device"], "cpu");
        assert_eq!(result["metrics"]["confidence_threshold"], 0.2);
        assert_eq!(
            result["artifacts"]["detection_overlay"]["bounds"],
            json!([1.0, 2.0, 3.0, 4.0])
        );
        assert!(result["artifacts"]["tree_points"].get("bounds").is_none());
        assert!(result["error"].is_null());
    }

    #[test]
    fn warnings_become_a_warning_status_with_a_message() {
        let result = execution_result(&output(vec!["a".into(), "b".into()]), "exec_1", 10, &[]);
        assert_eq!(result["status"], "warning");
        assert_eq!(result["metrics"]["execution_status"], "warning");
        assert_eq!(result["error"], "a; b");
    }

    #[test]
    fn plugin_output_flattens_detections() {
        let document = serde_json::to_value(output(Vec::new())).unwrap();
        assert_eq!(document["status"], "success");
        assert_eq!(document["statistics"]["plot_id"], Value::Null);
        assert_eq!(
            document["geojson"],
            r#"{"type":"FeatureCollection","features":[]}"#
        );
    }
}
