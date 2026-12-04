#![allow(dead_code)]

//! Module 10.8 — Change Visualization payload and structured analytical summary builders.

use serde::Serialize;

use crate::modules::module_10::analysis::coverage::VegetationCoverageChange;
use crate::modules::module_10::analysis::land_cover::LandCoverChange;
use crate::modules::module_10::analysis::tree_count::TreeCountChange;

/// Everything the 10.8 before/after viewer displays.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeVisualization {
    pub before_image_path: String,
    pub after_image_path: String,
    pub land_cover: Vec<LandCoverChange>,
    pub tree_count: Vec<TreeCountChange>,
    pub vegetation: Option<VegetationCoverageChange>,
}

/// Builds the 10.8 payload from comparison images and analysis results. Pure.
pub fn build_change_visualization(
    before_image_path: impl Into<String>,
    after_image_path: impl Into<String>,
    land_cover: Vec<LandCoverChange>,
    tree_count: Vec<TreeCountChange>,
    vegetation: Option<VegetationCoverageChange>,
) -> ChangeVisualization {
    ChangeVisualization {
        before_image_path: before_image_path.into(),
        after_image_path: after_image_path.into(),
        land_cover,
        tree_count,
        vegetation,
    }
}

/// Text summary lines of the 10.8 analytical panel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisSummary {
    pub land_cover_changes: Vec<String>,
    pub tree_count_changes: Vec<String>,
    pub vegetation_change: Option<String>,
}

/// Builds structured summary lines from land-cover, tree-count, and vegetation deltas. Pure.
pub fn describe_analytical_results(
    land_cover: &[LandCoverChange],
    tree_count: &[TreeCountChange],
    vegetation: Option<VegetationCoverageChange>,
) -> AnalysisSummary {
    AnalysisSummary {
        land_cover_changes: land_cover
            .iter()
            .filter(|change| change.changed)
            .map(|change| {
                format!(
                    "{}: {} -> {}",
                    change.location_id, change.before, change.after
                )
            })
            .collect(),
        tree_count_changes: tree_count
            .iter()
            .map(|change| {
                format!(
                    "{}: {:+} pohon ({})",
                    change.location_id,
                    change.change,
                    change.direction.label()
                )
            })
            .collect(),
        vegetation_change: vegetation
            .map(|change| format!("Perubahan: {:?} percentage points", change.change)),
    }
}
