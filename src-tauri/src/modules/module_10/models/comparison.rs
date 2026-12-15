#![allow(dead_code)]

//! Domain models for observations, comparison reports, and persisted comparison history.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::modules::module_10::analysis::{
    AnalysisSummary, ChangeVisualization, ImageObservation, LandCoverChange, LandCoverSummary,
    MagnitudeSummary, ObservationPeriod, SignificantChangeArea, SkippedImage, SpatialComparability,
    TreeCountChange, TreeCountSummary, VegetationCoverage, VegetationCoverageChange,
};
use crate::modules::module_10::functions::TemporalChangeResult;
use crate::modules::module_10::models::change_result::{
    Module11TemporalPayload, TreeDensityComparison,
};

/// 10.1 Multi-Date Image Management: a session's images grouped per date.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionObservationPeriods {
    pub session_id: Uuid,
    pub periods: Vec<ObservationPeriod>,
    pub skipped: Vec<SkippedImage>,
}

/// 10.3 Vegetation coverage change within a single multi-date session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VegetationChangeReport {
    pub before: ImageObservation,
    pub after: ImageObservation,
    pub interval_days: i64,
    pub spatial_comparability: SpatialComparability,
    pub before_coverage: VegetationCoverage,
    pub after_coverage: VegetationCoverage,
    pub change: VegetationCoverageChange,
}

/// Complete cross-session comparison result (M10.1–M10.8 + Module 11.5 contract).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionComparison {
    pub comparison_id: String,
    pub before: ImageObservation,
    pub after: ImageObservation,
    pub interval_days: i64,
    pub spatial_comparability: SpatialComparability,
    pub before_coverage: VegetationCoverage,
    pub after_coverage: VegetationCoverage,
    pub change: VegetationCoverageChange,
    pub magnitude: f64,
    pub magnitude_level: String,
    pub significance_threshold: f64,
    pub before_coverage_source: String,
    pub after_coverage_source: String,
    pub contributing_plugins: Vec<String>,
    pub land_cover_available: bool,
    pub land_cover_changes: Vec<LandCoverChange>,
    pub land_cover_summary: LandCoverSummary,
    pub tree_count_available: bool,
    pub tree_count_unavailable_reason: Option<String>,
    pub tree_count_changes: Vec<TreeCountChange>,
    pub tree_count_summary: TreeCountSummary,
    pub tree_density_comparison: Option<TreeDensityComparison>,
    pub location_magnitudes: Vec<SignificantChangeArea>,
    pub magnitude_summary: MagnitudeSummary,
    pub unmatched_locations: Vec<String>,
    pub skipped_images: Vec<SkippedImage>,
    pub visualization: ChangeVisualization,
    pub temporal_change_result: TemporalChangeResult,
    pub module11_payload: Module11TemporalPayload,
    pub summary: AnalysisSummary,
}

/// One consecutive step in a multi-session project timeline.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStepSummary {
    pub before_session_id: String,
    pub before_session_name: String,
    pub after_session_id: String,
    pub after_session_name: String,
    pub before_date: String,
    pub after_date: String,
    pub interval_days: i64,
    pub before_coverage_percent: f64,
    pub after_coverage_percent: f64,
    pub delta: f64,
    pub magnitude: f64,
    pub magnitude_level: String,
    pub significant: bool,
    pub before_source: String,
    pub after_source: String,
}

/// One period snapshot in a multi-period (2, 3, 5, 7+) comparison.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiPeriodSnapshot {
    pub session_id: String,
    pub session_name: String,
    pub observation: ImageObservation,
    pub date: String,
    pub coverage_percent: f64,
    pub coverage_source: String,
}

/// Chronological comparison across 2 or more user-selected periods/sessions.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiPeriodReport {
    pub project_id: String,
    pub periods: Vec<MultiPeriodSnapshot>,
    pub steps: Vec<TimelineStepSummary>,
    pub total_interval_days: i64,
    pub net_change_percent: f64,
    pub significance_threshold: f64,
}

/// One stored comparison row in `temporal_comparison`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub before_session_id: String,
    pub after_session_id: String,
    pub before_image_id: String,
    pub after_image_id: String,
    pub before_date: String,
    pub after_date: String,
    pub interval_days: i64,
    /// Metric key, e.g. `vegetation_coverage_percent`.
    pub metric: String,
    pub before_value: f64,
    pub after_value: f64,
    pub delta: f64,
    pub magnitude: f64,
    /// Severity tier: `rendah` (`< 5%`) | `sedang` (`5%–<15%`, default significance `10%`)
    /// | `tinggi` (`≥ 15%`). See `analysis::magnitude` for FAO FRA 2020 & Lu et al. (2004)
    /// threshold citations.
    pub magnitude_level: String,
    pub created_at: String,
}

/// Stored comparison fields for one metric of one session pair.
#[derive(Debug, Clone)]
pub struct NewComparison {
    pub project_id: Option<String>,
    pub before_session_id: String,
    pub after_session_id: String,
    pub before_image_id: String,
    pub after_image_id: String,
    pub before_date: String,
    pub after_date: String,
    pub interval_days: i64,
    pub metric: String,
    pub before_value: f64,
    pub after_value: f64,
    pub delta: f64,
    pub magnitude: f64,
    pub magnitude_level: String,
}
