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
    /// A `rusqlite` query failed.
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    /// A Diesel query failed.
    #[error(transparent)]
    Orm(#[from] diesel::result::Error),
    /// The database connection could not be opened.
    #[error("database connection failed: {0}")]
    Connection(String),
    /// A database lock was poisoned by a panicking thread.
    #[error("database lock poisoned: {0}")]
    Lock(String),
    /// A Module 9 plot operation failed; holds its message.
    #[error("{0}")]
    Plot(String),
    /// JSON could not be serialised or parsed.
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    /// A file operation failed.
    #[error("{context}: {source}")]
    Io {
        /// What was being done when the error happened.
        context: &'static str,
        /// The underlying I/O error.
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
    /// Indicator name.
    pub indicator: String,
    /// Unit of the indicator, when it has one.
    pub unit: Option<String>,
    /// Number of plots with a value for this indicator.
    pub plots: usize,
    /// Mean value across those plots.
    pub mean: f64,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
}

/// One plugin and how many images it has results for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginUsage {
    /// Plugin id.
    pub plugin_id: String,
    /// Images with a stored full-image result from this plugin.
    pub images: usize,
    /// Plots with stored indicators from this plugin.
    #[serde(default)]
    pub plots: usize,
    /// Time of the most recent run (RFC 3339), if any.
    pub last_run_at: Option<String>,
}

/// One `(plugin, count, last run)` row from a usage query, before image and
/// plot usage are merged into [`PluginUsage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageCount {
    /// Plugin id.
    pub plugin_id: String,
    /// Number of images or plots with a stored result.
    pub count: usize,
    /// Time of the most recent run (RFC 3339), if any.
    pub last_run_at: Option<String>,
}

/// One flight session summary for project/session statistics charts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionStat {
    /// Session id.
    pub session_id: String,
    /// Session name.
    pub session_name: String,
    /// Number of images in the session.
    pub images: usize,
    /// Number of images with GPS coordinates.
    pub geotagged_images: usize,
    /// Capture date of the earliest photograph, if known.
    pub date_start: Option<String>,
}

/// Everything the project dashboard shows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDashboard {
    /// Project id.
    pub project_id: String,
    /// Number of flight sessions.
    pub sessions: usize,
    /// Number of imported images.
    pub images: usize,
    /// Number of images with GPS coordinates.
    pub geotagged_images: usize,
    /// Number of plots.
    pub plots: usize,
    /// Total plot area in hectares.
    pub plot_area_ha: f64,
    /// All stored plugin outputs: `image_plugin_results + plot_plugin_runs`.
    pub plugin_results: usize,
    /// Stored full-image results (`plugin_image_result` rows).
    #[serde(default)]
    pub image_plugin_results: usize,
    /// Distinct (plot, plugin) pairs with stored indicators.
    #[serde(default)]
    pub plot_plugin_runs: usize,
    /// Mean, minimum and maximum of every indicator across the plots.
    pub indicator_aggregates: Vec<IndicatorAggregate>,
    /// Result counts per plugin.
    pub plugins: Vec<PluginUsage>,
    /// The most recent stored session comparison, if any.
    pub latest_comparison: Option<ComparisonRecord>,
    /// Image counts per flight session.
    #[serde(default)]
    pub session_stats: Vec<SessionStat>,
    /// Every stored plot indicator.
    #[serde(default)]
    pub plot_indicators: Vec<PlotIndicatorRow>,
    /// Every stored session comparison, newest first.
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
    /// Number of flight sessions.
    pub sessions: usize,
    /// Number of imported images.
    pub images: usize,
    /// Number of images with GPS coordinates.
    pub geotagged_images: usize,
    /// Number of plots.
    pub plots: usize,
    /// Number of stored full-image plugin results.
    pub image_plugin_results: usize,
    /// Number of distinct (plot, plugin) pairs with stored indicators.
    pub plot_plugin_runs: usize,
    /// Total plot area in square metres.
    pub plot_area_m2: f64,
}

/// One metric of one plugin run on one image.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginResultRow {
    /// Id of the analysed image.
    pub image_id: String,
    /// Path of the analysed image.
    pub file_path: String,
    /// Plugin id.
    pub plugin_id: String,
    /// Metric name.
    pub metric: String,
    /// Unit of the metric, when it has one.
    pub unit: Option<String>,
    /// Numeric value, when the metric is a number.
    pub value: Option<f64>,
    /// Text value, when the metric is not a number.
    pub text_value: Option<String>,
    /// Time of the run (RFC 3339).
    pub created_at: String,
}

/// One stored plugin run before its metrics JSON is flattened.
#[derive(Debug, Clone, PartialEq)]
pub struct RawPluginRun {
    /// Id of the analysed image.
    pub image_id: String,
    /// Path of the analysed image.
    pub file_path: String,
    /// Plugin id.
    pub plugin_id: String,
    /// Id of the plugin run, when stored.
    pub execution_id: Option<String>,
    /// The run's metrics as stored JSON.
    pub metrics_json: String,
    /// Time of the run (RFC 3339).
    pub created_at: String,
}

/// One plot indicator row, shared by the dashboard comparison view, CSV export, and HTML report.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlotIndicatorRow {
    /// Plot name.
    pub plot: String,
    /// Plugin id.
    pub plugin: String,
    /// Id of the plugin run, when stored.
    pub execution_id: Option<String>,
    /// Indicator name.
    pub indicator: String,
    /// Unit of the indicator, when it has one.
    pub unit: Option<String>,
    /// Numeric value, when the indicator is a number.
    pub value: Option<f64>,
    /// Text value, when the indicator is not a number.
    pub text_value: Option<String>,
    /// Time the value was stored (RFC 3339).
    pub created_at: String,
}

/// One unified row in the plugin-results CSV export, tagged with a 1-based
/// `execution_no` so rows from the same plugin run are clearly grouped.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportMetricRow {
    /// 1-based number of the plugin run the row belongs to.
    pub execution_no: usize,
    /// Kind of target: an image or a plot.
    pub source: String,
    /// Name of the image or plot.
    pub target: String,
    /// Plugin id.
    pub plugin: String,
    /// Indicator or metric name.
    pub indicator: String,
    /// Unit, when there is one.
    pub unit: Option<String>,
    /// Numeric value, when there is one.
    pub value: Option<f64>,
    /// Text value, when the value is not a number.
    pub text_value: Option<String>,
    /// Time the value was stored (RFC 3339).
    pub created_at: String,
}

/// Optional filter matching the Module 11 Plugin Result Explorer controls.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginExportFilter {
    /// Only rows from this plugin.
    pub plugin: Option<String>,
    /// Only rows from this kind of target (image or plot).
    pub source: Option<String>,
    /// Free-text search over the row fields.
    pub query: Option<String>,
    /// Only rows stored at or after this time (RFC 3339).
    pub since_iso: Option<String>,
}

/// Per-image metadata and Module 1 quality-check results for exports and reports.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetadataRow {
    /// Image id.
    pub id: String,
    /// Name of the project the image belongs to.
    pub project_name: String,
    /// Session id.
    pub session_id: String,
    /// Session name.
    pub session_name: String,
    /// File name of the image.
    pub filename: String,
    /// Capture time from EXIF.
    pub captured_at: Option<String>,
    /// Latitude in decimal degrees.
    pub latitude: Option<f64>,
    /// Longitude in decimal degrees.
    pub longitude: Option<f64>,
    /// GPS altitude above sea level, in metres.
    pub gps_altitude_m: Option<f64>,
    /// Height above the take-off point, in metres.
    pub relative_altitude_m: Option<f64>,
    /// Camera heading in degrees clockwise from north.
    pub heading_deg: Option<f64>,
    /// Ground sample distance in metres per pixel.
    pub gsd_m: Option<f64>,
    /// How the ground sample distance was obtained.
    pub gsd_source: Option<String>,
    /// Width in pixels.
    pub width: Option<i64>,
    /// Height in pixels.
    pub height: Option<i64>,
    /// File format.
    pub format: Option<String>,
    /// Camera manufacturer.
    pub make: Option<String>,
    /// Camera model.
    pub camera_model: Option<String>,
    /// Focal length in millimetres.
    pub focal_length_mm: Option<f64>,
    /// 35 mm equivalent focal length.
    pub focal_length_35mm: Option<i64>,
    /// Sharpness score from blur detection.
    pub blur_score: Option<f64>,
    /// Whether the image was marked as blurry.
    pub is_blurry: Option<bool>,
    /// Exposure check result.
    pub exposure_status: Option<String>,
    /// Whether a plugin may analyse the image.
    pub analysis_ready: Option<bool>,
}

impl PlotIndicatorRow {
    /// Display value: the number (with its unit) when present, otherwise the
    /// text. Pure.
    pub fn display(&self) -> String {
        format_metric_value(self.value, self.unit.as_deref(), self.text_value.as_deref())
    }
}
