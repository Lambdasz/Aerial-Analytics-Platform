//! Module 11 — domain data and the module error type.
//!
//! # Purity
//!
//! Plain immutable data. The only behaviour here is
//! [`PlotIndicatorRow::display`], which is pure.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::transform::format_metric_value;
use crate::modules::module_09::plots::PlotError;
use crate::modules::module_10::comparisons::ComparisonRecord;

/// Everything that can go wrong in Module 11.
///
/// `Database` and `Serialization` are `transparent`, so their messages read
/// exactly like the underlying `rusqlite` / `serde_json` errors did before.
#[derive(Debug, Error)]
pub enum Module11Error {
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Orm(#[from] diesel::result::Error),
    #[error("database connection failed: {0}")]
    Connection(String),
    #[error("database lock poisoned: {0}")]
    Lock(String),
    #[error("{0}")]
    Plot(String),
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
}

impl From<PlotError> for Module11Error {
    fn from(error: PlotError) -> Self {
        Module11Error::Plot(error.0)
    }
}

/// Aggregate of one indicator across a project's plots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorAggregate {
    pub indicator: String,
    pub unit: Option<String>,
    pub plots: usize,
    pub mean: f64,
    pub min: f64,
    pub max: f64,
}

/// One plugin and how many images it has results for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginUsage {
    pub plugin_id: String,
    /// Images with a stored full-image result from this plugin.
    pub images: usize,
    /// Plots with stored indicators from this plugin.
    #[serde(default)]
    pub plots: usize,
    pub last_run_at: Option<String>,
}

/// One `(plugin, count, last run)` row from a usage query, before image and
/// plot usage are merged into [`PluginUsage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageCount {
    pub plugin_id: String,
    pub count: usize,
    pub last_run_at: Option<String>,
}

/// One flight session summary for project/session statistics charts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionStat {
    pub session_id: String,
    pub session_name: String,
    pub images: usize,
    pub geotagged_images: usize,
    pub date_start: Option<String>,
}

/// Everything the project dashboard shows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDashboard {
    pub project_id: String,
    pub sessions: usize,
    pub images: usize,
    pub geotagged_images: usize,
    pub plots: usize,
    pub plot_area_ha: f64,
    /// All stored plugin outputs: `image_plugin_results + plot_plugin_runs`.
    pub plugin_results: usize,
    /// Stored full-image results (`plugin_image_result` rows).
    #[serde(default)]
    pub image_plugin_results: usize,
    /// Distinct (plot, plugin) pairs with stored indicators.
    #[serde(default)]
    pub plot_plugin_runs: usize,
    pub indicator_aggregates: Vec<IndicatorAggregate>,
    pub plugins: Vec<PluginUsage>,
    pub latest_comparison: Option<ComparisonRecord>,
    #[serde(default)]
    pub session_stats: Vec<SessionStat>,
    #[serde(default)]
    pub plot_indicators: Vec<PlotIndicatorRow>,
    #[serde(default)]
    pub comparisons: Vec<ComparisonRecord>,
}

/// The scalar figures of a dashboard, as read from the database.
///
/// Grouped into one `Copy` value so the pure assembler
/// [`super::transform::build_dashboard_from_parts`] takes a few clear
/// arguments instead of ten loose numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DashboardCounts {
    pub sessions: usize,
    pub images: usize,
    pub geotagged_images: usize,
    pub plots: usize,
    pub image_plugin_results: usize,
    pub plot_plugin_runs: usize,
    pub plot_area_m2: f64,
}

/// One metric of one plugin run on one image.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginResultRow {
    pub image_id: String,
    pub file_path: String,
    pub plugin_id: String,
    pub metric: String,
    pub unit: Option<String>,
    pub value: Option<f64>,
    pub text_value: Option<String>,
    pub created_at: String,
}

/// One stored plugin run before its metrics JSON is flattened.
#[derive(Debug, Clone, PartialEq)]
pub struct RawPluginRun {
    pub image_id: String,
    pub file_path: String,
    pub plugin_id: String,
    pub execution_id: Option<String>,
    pub metrics_json: String,
    pub created_at: String,
}

/// One plot indicator row, shared by the dashboard comparison view, CSV export, and HTML report.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlotIndicatorRow {
    pub plot: String,
    pub plugin: String,
    pub execution_id: Option<String>,
    pub indicator: String,
    pub unit: Option<String>,
    pub value: Option<f64>,
    pub text_value: Option<String>,
    pub created_at: String,
}

/// One unified row in the plugin-results CSV export, tagged with a 1-based
/// `execution_no` so rows from the same plugin run are clearly grouped.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportMetricRow {
    pub execution_no: usize,
    pub source: String,
    pub target: String,
    pub plugin: String,
    pub indicator: String,
    pub unit: Option<String>,
    pub value: Option<f64>,
    pub text_value: Option<String>,
    pub created_at: String,
}

/// Optional filter matching the Module 11 Plugin Result Explorer controls.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginExportFilter {
    pub plugin: Option<String>,
    pub source: Option<String>,
    pub query: Option<String>,
    pub since_iso: Option<String>,
}

/// Per-image metadata and Module 1 quality-check results for exports and reports.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetadataRow {
    pub id: String,
    pub project_name: String,
    pub session_id: String,
    pub session_name: String,
    pub filename: String,
    pub captured_at: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub gps_altitude_m: Option<f64>,
    pub relative_altitude_m: Option<f64>,
    pub heading_deg: Option<f64>,
    pub gsd_m: Option<f64>,
    pub gsd_source: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: Option<String>,
    pub make: Option<String>,
    pub camera_model: Option<String>,
    pub focal_length_mm: Option<f64>,
    pub focal_length_35mm: Option<i64>,
    pub blur_score: Option<f64>,
    pub is_blurry: Option<bool>,
    pub exposure_status: Option<String>,
    pub analysis_ready: Option<bool>,
}

impl PlotIndicatorRow {
    /// Display value: the number (with its unit) when present, otherwise the
    /// text. Pure.
    pub fn display(&self) -> String {
        format_metric_value(self.value, self.unit.as_deref(), self.text_value.as_deref())
    }
}
