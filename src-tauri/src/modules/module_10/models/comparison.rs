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
    /// Id of the session.
    pub session_id: Uuid,
    /// The session's images grouped by capture date.
    pub periods: Vec<ObservationPeriod>,
    /// Images left out, with the reason.
    pub skipped: Vec<SkippedImage>,
}

/// 10.3 Vegetation coverage change within a single multi-date session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VegetationChangeReport {
    /// The earlier observation.
    pub before: ImageObservation,
    /// The later observation.
    pub after: ImageObservation,
    /// Days between the two observations.
    pub interval_days: i64,
    /// Whether the two images cover the same place.
    pub spatial_comparability: SpatialComparability,
    /// Coverage of the earlier image.
    pub before_coverage: VegetationCoverage,
    /// Coverage of the later image.
    pub after_coverage: VegetationCoverage,
    /// The coverage change.
    pub change: VegetationCoverageChange,
}

/// Complete cross-session comparison result (M10.1–M10.8 + Module 11.5 contract).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionComparison {
    /// Id under which the comparison is stored.
    pub comparison_id: String,
    /// Observation from the baseline session.
    pub before: ImageObservation,
    /// Observation from the comparison session.
    pub after: ImageObservation,
    /// Days between the two observations.
    pub interval_days: i64,
    /// Whether the two images cover the same place.
    pub spatial_comparability: SpatialComparability,
    /// Coverage of the baseline image.
    pub before_coverage: VegetationCoverage,
    /// Coverage of the comparison image.
    pub after_coverage: VegetationCoverage,
    /// The coverage change.
    pub change: VegetationCoverageChange,
    /// Absolute size of the coverage change.
    pub magnitude: f64,
    /// Magnitude class of the change.
    pub magnitude_level: String,
    /// Threshold, in percentage points, a change must reach to count as significant.
    pub significance_threshold: f64,
    /// Where the baseline coverage came from (a stored plugin result or the built-in index).
    pub before_coverage_source: String,
    /// Where the comparison coverage came from.
    pub after_coverage_source: String,
    /// Plugins whose stored results were used.
    pub contributing_plugins: Vec<String>,
    /// Whether land-cover results exist for both images.
    pub land_cover_available: bool,
    /// Land-cover changes per location.
    pub land_cover_changes: Vec<LandCoverChange>,
    /// Summary of the land-cover changes.
    pub land_cover_summary: LandCoverSummary,
    /// Whether tree counts exist for both images.
    pub tree_count_available: bool,
    /// Why the tree count comparison is unavailable, if it is.
    pub tree_count_unavailable_reason: Option<String>,
    /// Tree count changes per location.
    pub tree_count_changes: Vec<TreeCountChange>,
    /// Summary of the tree count changes.
    pub tree_count_summary: TreeCountSummary,
    /// Tree density comparison, when both runs report a density.
    pub tree_density_comparison: Option<TreeDensityComparison>,
    /// Change magnitude per location, with its significance.
    pub location_magnitudes: Vec<SignificantChangeArea>,
    /// Summary of the change magnitudes.
    pub magnitude_summary: MagnitudeSummary,
    /// Locations present in only one of the two sessions.
    pub unmatched_locations: Vec<String>,
    /// Images left out, with the reason.
    pub skipped_images: Vec<SkippedImage>,
    /// Data for the before/after view.
    pub visualization: ChangeVisualization,
    /// The result in the shape the dashboard reads.
    pub temporal_change_result: TemporalChangeResult,
    /// Typed payload prepared for the dashboard.
    pub module11_payload: Module11TemporalPayload,
    /// Readable summary lines.
    pub summary: AnalysisSummary,
}

/// One consecutive step in a multi-session project timeline.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStepSummary {
    /// Baseline session id.
    pub before_session_id: String,
    /// Baseline session name.
    pub before_session_name: String,
    /// Comparison session id.
    pub after_session_id: String,
    /// Comparison session name.
    pub after_session_name: String,
    /// Baseline observation date.
    pub before_date: String,
    /// Comparison observation date.
    pub after_date: String,
    /// Days between the two observations.
    pub interval_days: i64,
    /// Baseline coverage in percent.
    pub before_coverage_percent: f64,
    /// Comparison coverage in percent.
    pub after_coverage_percent: f64,
    /// Comparison minus baseline, in percentage points.
    pub delta: f64,
    /// Absolute size of the change.
    pub magnitude: f64,
    /// Magnitude class of the change.
    pub magnitude_level: String,
    /// Whether the change passes the significance threshold.
    pub significant: bool,
    /// Where the baseline coverage came from.
    pub before_source: String,
    /// Where the comparison coverage came from.
    pub after_source: String,
}

/// One period snapshot in a multi-period (2, 3, 5, 7+) comparison.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiPeriodSnapshot {
    /// Session id.
    pub session_id: String,
    /// Session name.
    pub session_name: String,
    /// The observation representing the session.
    pub observation: ImageObservation,
    /// Observation date.
    pub date: String,
    /// Coverage in percent.
    pub coverage_percent: f64,
    /// Where the coverage came from.
    pub coverage_source: String,
}

/// Chronological comparison across 2 or more user-selected periods/sessions.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiPeriodReport {
    /// Project id.
    pub project_id: String,
    /// The selected periods in date order.
    pub periods: Vec<MultiPeriodSnapshot>,
    /// One step per pair of consecutive periods.
    pub steps: Vec<TimelineStepSummary>,
    /// Days from the first to the last period.
    pub total_interval_days: i64,
    /// Coverage of the last period minus the first, in percentage points.
    pub net_change_percent: f64,
    /// Threshold, in percentage points, a change must reach to count as significant.
    pub significance_threshold: f64,
}

/// One stored comparison row in `temporal_comparison`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonRecord {
    /// Comparison id.
    pub id: String,
    /// Project id, if known.
    pub project_id: Option<String>,
    /// Baseline session id.
    pub before_session_id: String,
    /// Comparison session id.
    pub after_session_id: String,
    /// Baseline image id.
    pub before_image_id: String,
    /// Comparison image id.
    pub after_image_id: String,
    /// Baseline observation date.
    pub before_date: String,
    /// Comparison observation date.
    pub after_date: String,
    /// Days between the two observations.
    pub interval_days: i64,
    /// Metric key, e.g. `vegetation_coverage_percent`.
    pub metric: String,
    /// Baseline value.
    pub before_value: f64,
    /// Comparison value.
    pub after_value: f64,
    /// Comparison value minus baseline value.
    pub delta: f64,
    /// Absolute size of the change.
    pub magnitude: f64,
    /// Severity tier: `rendah` (`< 5%`) | `sedang` (`5%–<15%`, default significance `10%`)
    /// | `tinggi` (`≥ 15%`). See `analysis::magnitude` for FAO FRA 2020 & Lu et al. (2004)
    /// threshold citations.
    pub magnitude_level: String,
    /// Time the comparison was stored (RFC 3339).
    pub created_at: String,
}

/// Stored comparison fields for one metric of one session pair.
#[derive(Debug, Clone)]
pub struct NewComparison {
    /// Project id, if known.
    pub project_id: Option<String>,
    /// Baseline session id.
    pub before_session_id: String,
    /// Comparison session id.
    pub after_session_id: String,
    /// Baseline image id.
    pub before_image_id: String,
    /// Comparison image id.
    pub after_image_id: String,
    /// Baseline observation date.
    pub before_date: String,
    /// Comparison observation date.
    pub after_date: String,
    /// Days between the two observations.
    pub interval_days: i64,
    /// Metric key.
    pub metric: String,
    /// Baseline value.
    pub before_value: f64,
    /// Comparison value.
    pub after_value: f64,
    /// Comparison value minus baseline value.
    pub delta: f64,
    /// Absolute size of the change.
    pub magnitude: f64,
    /// Magnitude class of the change.
    pub magnitude_level: String,
}
