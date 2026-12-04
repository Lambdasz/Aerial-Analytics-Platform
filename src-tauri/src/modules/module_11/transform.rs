//! Module 11 — pure data transformations.
//!
//! # Purity
//!
//! Every function here is pure: the same input always gives the same output,
//! nothing is read from the database, the filesystem or the clock, and inputs
//! are only borrowed (`&T`, `&str`, `&[T]`) or moved in by value.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::models::{
    DashboardCounts, IndicatorAggregate, PlotIndicatorRow, PluginResultRow, PluginUsage,
    ProjectDashboard, RawPluginRun, SessionStat,
};
use crate::modules::module_09::indicators::default_unit;
use crate::modules::module_10::comparisons::ComparisonRecord;

/// Square metres in one hectare.
pub const SQUARE_METRES_PER_HECTARE: f64 = 10_000.0;
/// Smallest number of explorer rows a caller may ask for.
pub const MIN_RESULT_LIMIT: usize = 1;
/// Largest number of explorer rows a caller may ask for.
pub const MAX_RESULT_LIMIT: usize = 500;

/// Converts square metres to hectares. Pure.
pub fn m2_to_hectares(area_m2: f64) -> f64 {
    area_m2 / SQUARE_METRES_PER_HECTARE
}

/// Keeps an explorer row limit inside `1..=500`. Pure.
pub fn clamp_result_limit(limit: usize) -> usize {
    limit.clamp(MIN_RESULT_LIMIT, MAX_RESULT_LIMIT)
}

/// Last path segment of a Unix or Windows path. Pure.
///
/// Returns a slice of the input, so no new `String` is allocated; the result
/// borrows from `path` and cannot outlive it.
pub fn extract_filename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Display text for one metric: the number (with unit when present),
/// otherwise the text, otherwise empty. Pure.
pub fn format_metric_value(
    value: Option<f64>,
    unit: Option<&str>,
    text_value: Option<&str>,
) -> String {
    match (value, text_value) {
        (Some(number), _) => match unit.unwrap_or("") {
            "" => format!("{number:.4}"),
            unit => format!("{number:.4} {unit}"),
        },
        (None, Some(text)) => text.to_string(),
        (None, None) => String::new(),
    }
}

/// A delta with an explicit `+` for non-negative values, two decimals. Pure.
pub fn format_signed_delta(delta: f64) -> String {
    let sign = if delta >= 0.0 { "+" } else { "" };
    format!("{sign}{delta:.2}")
}

/// Splits one JSON metric into `(number, text)`; `None` for arrays, objects
/// and `null`, which the explorer does not show. Pure.
pub fn parse_metric_value(value: &Value) -> Option<(Option<f64>, Option<String>)> {
    match value {
        Value::Number(number) => Some((number.as_f64(), None)),
        Value::String(text) => Some((None, Some(text.clone()))),
        Value::Bool(flag) => Some((Some(f64::from(u8::from(*flag))), Some(flag.to_string()))),
        _ => None,
    }
}

/// Preferred artifact keys when locating a preview raster overlay.
const PREFERRED_OVERLAY_KEYS: [&str; 7] = [
    "detection_overlay",
    "overlay",
    "condition_map",
    "classification_map",
    "mask_raster",
    "vegetation_mask",
    "mask_image",
];

/// Maps a density unit code (`"per_ha"`, `"per_m2"`) to a readable unit label. Pure.
pub fn format_density_unit(raw: &str) -> Option<&str> {
    match raw.trim() {
        "" => None,
        "per_ha" => Some("trees/ha"),
        "per_m2" => Some("trees/m²"),
        other => Some(other),
    }
}

/// Fallback units for analytical plugin metrics across Modules 4–8 (including
/// Module 7's 7 tree-detection metrics and Module 8's land-cover metrics), kept
/// inside Module 11 so other modules remain untouched. Pure.
pub fn extra_metric_unit(key: &str) -> Option<&'static str> {
    match key {
        "analysis_area_m2" | "canopy_area_sqm" | "vegetation_area_m2" | "bare_soil_area_m2"
        | "water_area_m2" | "built_up_area_m2" | "other_area_m2" => Some("m²"),
        "removed_low_confidence" | "trees_outside_aoi" | "tree_cluster_count" | "count_metric" => {
            Some("items")
        }
        "average_plot_coverage"
        | "canopy_density_pct"
        | "vegetation_pct"
        | "bare_soil_pct"
        | "water_pct"
        | "built_up_pct"
        | "other_pct"
        | "unclassified_pct" => Some("%"),
        "total_pixels_analyzed" => Some("px"),
        "gsd_m_per_px" => Some("m/px"),
        _ => None,
    }
}

/// Resolves the unit for `key` within a plugin `metrics` object, supporting
/// sibling-driven dynamic units (`tree_density` paired with `tree_density_unit`),
/// Module 9's [`default_unit`], and Module 11's [`extra_metric_unit`]. Pure.
pub fn resolve_metric_unit(key: &str, metrics: &serde_json::Map<String, Value>) -> Option<String> {
    if key == "tree_density" {
        if let Some(unit) = metrics
            .get("tree_density_unit")
            .and_then(Value::as_str)
            .and_then(format_density_unit)
        {
            return Some(unit.to_string());
        }
    }
    default_unit(key)
        .or_else(|| extra_metric_unit(key))
        .map(str::to_string)
}

fn non_empty_path(artifact: &Value) -> Option<String> {
    artifact
        .get("file_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string)
}

/// Extracts `(overlay_path, output_json_path)` from a stored `artifacts` JSON
/// string without touching the filesystem. Pure.
pub fn extract_run_artifact_paths(artifacts_json: &str) -> (Option<String>, Option<String>) {
    let parsed: Option<Value> = serde_json::from_str(artifacts_json).ok();
    let Some(artifacts) = parsed.as_ref().and_then(Value::as_object) else {
        return (None, None);
    };

    let overlay_path = PREFERRED_OVERLAY_KEYS
        .iter()
        .filter_map(|key| artifacts.get(*key))
        .chain(artifacts.values())
        .find_map(|artifact| {
            let is_image = artifact
                .get("format")
                .and_then(Value::as_str)
                .is_some_and(|fmt| fmt.starts_with("image/"));
            is_image.then(|| non_empty_path(artifact)).flatten()
        });

    let output_json_path = artifacts
        .get("plugin_output")
        .into_iter()
        .chain(artifacts.values())
        .find_map(|artifact| {
            let is_json = artifact
                .get("format")
                .and_then(Value::as_str)
                .is_some_and(|fmt| fmt == "application/json")
                || artifact
                    .get("file_path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| path.ends_with("plugin_output.json"));
            is_json.then(|| non_empty_path(artifact)).flatten()
        });

    (overlay_path, output_json_path)
}

/// Flattens one stored run into one explorer row per supported metric.
/// Malformed metrics JSON yields no rows instead of an error. Pure.
pub fn flatten_plugin_run(run: &RawPluginRun) -> Vec<PluginResultRow> {
    let (overlay_path, output_json_path) = extract_run_artifact_paths(&run.artifacts_json);
    let parsed: Option<Value> = serde_json::from_str(&run.metrics_json).ok();
    parsed
        .as_ref()
        .and_then(Value::as_object)
        .map(|metrics| {
            metrics
                .iter()
                .filter_map(|(metric, value)| {
                    parse_metric_value(value).map(|(number, text)| PluginResultRow {
                        image_id: run.image_id.clone(),
                        file_path: run.file_path.clone(),
                        plugin_id: run.plugin_id.clone(),
                        metric: metric.clone(),
                        unit: resolve_metric_unit(metric, metrics),
                        value: number,
                        text_value: text,
                        created_at: run.created_at.clone(),
                        overlay_path: overlay_path.clone(),
                        output_json_path: output_json_path.clone(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Flattens every run, keeping the input order. Pure.
///
/// `flatten_plugin_run` is pure and `RawPluginRun` is immutable, so this could
/// switch to `rayon`'s `par_iter()` for very large inputs. The explorer caps
/// rows at [`MAX_RESULT_LIMIT`], where a thread pool costs more than it saves,
/// so the sequential iterator stays.
pub fn flatten_plugin_runs(runs: &[RawPluginRun]) -> Vec<PluginResultRow> {
    runs.iter().flat_map(flatten_plugin_run).collect()
}

/// Adapts one stored plot indicator row (Module 9) into the explorer row shape
/// so plot/AOI plugin executions appear alongside image plugin executions. Pure.
pub fn plot_indicator_to_result_row(row: &PlotIndicatorRow) -> PluginResultRow {
    PluginResultRow {
        image_id: format!("plot:{}", row.plot),
        file_path: format!("Plot: {}", row.plot),
        plugin_id: row.plugin.clone(),
        metric: row.indicator.clone(),
        unit: row.unit.clone().or_else(|| {
            default_unit(&row.indicator)
                .or_else(|| extra_metric_unit(&row.indicator))
                .map(str::to_string)
        }),
        value: row.value,
        text_value: row.text_value.clone(),
        created_at: row.created_at.clone(),
        overlay_path: None,
        output_json_path: None,
    }
}

/// Supplements plot-level indicator aggregates with numeric metrics from
/// image-level plugin runs (`plugin_image_result`) for any indicator not
/// already aggregated across plots. Pure.
pub fn merge_indicator_aggregates(
    plot_aggregates: Vec<IndicatorAggregate>,
    image_rows: &[PluginResultRow],
) -> Vec<IndicatorAggregate> {
    let existing_plot_indicators: BTreeSet<&str> = plot_aggregates
        .iter()
        .map(|agg| agg.indicator.as_str())
        .collect();

    let image_groups = image_rows
        .iter()
        .filter_map(|row| {
            let value = row.value?;
            if existing_plot_indicators.contains(row.metric.as_str()) {
                return None;
            }
            Some((row.metric.as_str(), row.unit.as_deref(), value))
        })
        .fold(
            BTreeMap::<(&str, Option<&str>), (usize, f64, f64, f64)>::new(),
            |mut acc, (metric, unit, value)| {
                let entry = acc.entry((metric, unit)).or_insert((0, 0.0, value, value));
                entry.0 += 1;
                entry.1 += value;
                entry.2 = entry.2.min(value);
                entry.3 = entry.3.max(value);
                acc
            },
        );

    let image_aggregates =
        image_groups
            .into_iter()
            .map(
                |((metric, unit), (count, sum, min, max))| IndicatorAggregate {
                    indicator: metric.to_string(),
                    unit: unit.map(str::to_string),
                    plots: count,
                    mean: sum / (count as f64),
                    min,
                    max,
                },
            );

    let mut combined: Vec<IndicatorAggregate> = plot_aggregates
        .into_iter()
        .chain(image_aggregates)
        .collect();
    combined.sort_by(|left, right| {
        left.indicator
            .cmp(&right.indicator)
            .then_with(|| left.unit.cmp(&right.unit))
    });
    combined
}

/// Combines per-plugin usage from image runs and plot runs, summing counts and
/// keeping the latest timestamp per plugin, sorted by plugin id. Pure.
pub fn merge_plugin_usage(
    image_usage: &[PluginUsage],
    plot_usage: &[PluginUsage],
) -> Vec<PluginUsage> {
    let merged = image_usage.iter().chain(plot_usage.iter()).fold(
        BTreeMap::<&str, (usize, Option<&str>)>::new(),
        |mut acc, item| {
            let entry = acc.entry(item.plugin_id.as_str()).or_insert((0, None));
            entry.0 += item.images;
            if let Some(ts) = item.last_run_at.as_deref() {
                if entry.1.is_none_or(|prev| ts > prev) {
                    entry.1 = Some(ts);
                }
            }
            acc
        },
    );
    merged
        .into_iter()
        .map(|(plugin_id, (images, last_run_at))| PluginUsage {
            plugin_id: plugin_id.to_string(),
            images,
            last_run_at: last_run_at.map(str::to_string),
        })
        .collect()
}

/// Combines image and plot plugin result rows, newest first, capped at `limit`. Pure.
pub fn merge_plugin_result_rows(
    image_rows: Vec<PluginResultRow>,
    plot_rows: Vec<PluginResultRow>,
    limit: usize,
) -> Vec<PluginResultRow> {
    let mut combined: Vec<PluginResultRow> = image_rows.into_iter().chain(plot_rows).collect();
    combined.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| left.plugin_id.cmp(&right.plugin_id))
            .then_with(|| left.metric.cmp(&right.metric))
    });
    combined.truncate(clamp_result_limit(limit));
    combined
}

/// `(file name, plugin, metric, formatted value)` for the report table. Pure.
pub fn to_explorer_display_row(row: &PluginResultRow) -> (String, String, String, String) {
    (
        extract_filename(&row.file_path).to_string(),
        row.plugin_id.clone(),
        row.metric.clone(),
        format_metric_value(row.value, row.unit.as_deref(), row.text_value.as_deref()),
    )
}

/// Assembles the dashboard from figures already read from the database. Pure.
///
/// The vectors are moved in, so they become part of the dashboard without
/// being copied.
pub fn build_dashboard_from_parts(
    project_id: &str,
    counts: DashboardCounts,
    indicator_aggregates: Vec<IndicatorAggregate>,
    plugins: Vec<PluginUsage>,
    latest_comparison: Option<ComparisonRecord>,
) -> ProjectDashboard {
    ProjectDashboard {
        project_id: project_id.to_string(),
        sessions: counts.sessions,
        images: counts.images,
        geotagged_images: counts.geotagged_images,
        plots: counts.plots,
        plot_area_ha: m2_to_hectares(counts.plot_area_m2),
        plugin_results: counts.plugin_results,
        indicator_aggregates,
        plugins,
        latest_comparison,
        session_stats: Vec::new(),
        plot_indicators: Vec::new(),
        comparisons: Vec::new(),
    }
}

/// Attaches session statistics, per-plot indicators, and temporal comparison
/// history to an assembled [`ProjectDashboard`]. Pure.
pub fn with_dashboard_details(
    dashboard: ProjectDashboard,
    session_stats: Vec<SessionStat>,
    plot_indicators: Vec<PlotIndicatorRow>,
    comparisons: Vec<ComparisonRecord>,
) -> ProjectDashboard {
    ProjectDashboard {
        session_stats,
        plot_indicators,
        comparisons,
        ..dashboard
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(metrics_json: &str) -> RawPluginRun {
        RawPluginRun {
            image_id: "img1".into(),
            file_path: "/data/flight/a.jpg".into(),
            plugin_id: "vegetation-coverage-analytics".into(),
            execution_id: Some("exec-1".into()),
            metrics_json: metrics_json.into(),
            artifacts_json: "{}".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn converts_square_metres_to_hectares() {
        assert_eq!(m2_to_hectares(0.0), 0.0);
        assert_eq!(m2_to_hectares(25_000.0), 2.5);
    }

    #[test]
    fn clamps_limits_into_range() {
        assert_eq!(clamp_result_limit(0), 1);
        assert_eq!(clamp_result_limit(200), 200);
        assert_eq!(clamp_result_limit(10_000), 500);
    }

    #[test]
    fn extracts_file_names_from_unix_and_windows_paths() {
        assert_eq!(extract_filename("/tmp/a.jpg"), "a.jpg");
        assert_eq!(extract_filename("C:\\flights\\b.dng"), "b.dng");
        assert_eq!(extract_filename("plain.jpg"), "plain.jpg");
    }

    #[test]
    fn formats_metric_values() {
        assert_eq!(
            format_metric_value(Some(40.0), Some("%"), None),
            "40.0000 %"
        );
        assert_eq!(format_metric_value(Some(0.5), None, None), "0.5000");
        assert_eq!(format_metric_value(Some(0.5), Some(""), None), "0.5000");
        assert_eq!(format_metric_value(None, None, Some("medium")), "medium");
        assert_eq!(format_metric_value(None, Some("%"), None), "");
    }

    #[test]
    fn formats_signed_deltas() {
        assert_eq!(format_signed_delta(12.345), "+12.35");
        assert_eq!(format_signed_delta(0.0), "+0.00");
        assert_eq!(format_signed_delta(-5.6), "-5.60");
    }

    #[test]
    fn parses_supported_metric_values_only() {
        assert_eq!(parse_metric_value(&json!(43.1)), Some((Some(43.1), None)));
        assert_eq!(
            parse_metric_value(&json!("medium")),
            Some((None, Some("medium".into())))
        );
        assert_eq!(
            parse_metric_value(&json!(true)),
            Some((Some(1.0), Some("true".into())))
        );
        assert_eq!(parse_metric_value(&json!(null)), None);
        assert_eq!(parse_metric_value(&json!([1, 2])), None);
        assert_eq!(parse_metric_value(&json!({ "a": 1 })), None);
    }

    #[test]
    fn flattens_one_run_with_units() {
        let rows = flatten_plugin_run(&run(
            r#"{"coverage_percentage": 43.1, "classification": "medium", "skip": [1]}"#,
        ));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].metric, "coverage_percentage");
        assert_eq!(rows[0].unit.as_deref(), Some("%"));
        assert_eq!(rows[0].value, Some(43.1));
        assert_eq!(rows[1].text_value.as_deref(), Some("medium"));
    }

    #[test]
    fn malformed_metrics_yield_no_rows() {
        assert!(flatten_plugin_run(&run("not json")).is_empty());
        assert!(flatten_plugin_run(&run("[1, 2]")).is_empty());
    }

    #[test]
    fn flattens_many_runs_in_order() {
        let rows = flatten_plugin_runs(&[run(r#"{"a": 1}"#), run(r#"{"b": 2, "c": 3}"#)]);
        let metrics: Vec<&str> = rows.iter().map(|row| row.metric.as_str()).collect();
        assert_eq!(metrics, ["a", "b", "c"]);
    }

    #[test]
    fn explorer_display_rows_use_file_names() {
        let row = &flatten_plugin_run(&run(r#"{"coverage_percentage": 43.1}"#))[0];
        assert_eq!(
            to_explorer_display_row(row),
            (
                "a.jpg".to_string(),
                "vegetation-coverage-analytics".to_string(),
                "coverage_percentage".to_string(),
                "43.1000 %".to_string()
            )
        );
    }

    #[test]
    fn assembles_dashboard_without_a_database() {
        let counts = DashboardCounts {
            sessions: 2,
            images: 10,
            geotagged_images: 8,
            plots: 3,
            plugin_results: 4,
            plot_area_m2: 50_000.0,
        };
        let dashboard = build_dashboard_from_parts("p1", counts, Vec::new(), Vec::new(), None);
        assert_eq!(dashboard.project_id, "p1");
        assert_eq!(dashboard.sessions, 2);
        assert_eq!(dashboard.geotagged_images, 8);
        assert_eq!(dashboard.plot_area_ha, 5.0);
        assert!(dashboard.latest_comparison.is_none());
    }

    #[test]
    fn flattens_tree_detection_seven_metrics_and_artifacts() {
        let tree_run = RawPluginRun {
            image_id: "img-tree".into(),
            file_path: "/data/flight/DJI_0042.JPG".into(),
            plugin_id: "tree-detection-counting".into(),
            execution_id: Some("exec-m7".into()),
            metrics_json: json!({
                "tree_count": 42,
                "avg_confidence": 0.81,
                "removed_low_confidence": 7,
                "trees_outside_aoi": 5,
                "analysis_area_m2": 83470.2,
                "tree_density": 5.03,
                "tree_density_unit": "per_ha",
            })
            .to_string(),
            artifacts_json: json!({
                "detection_overlay": {
                    "file_path": "/runs/exec-m7/exec-m7_detection_overlay.png",
                    "format": "image/png",
                    "bounds": [116.85, -1.24, 116.86, -1.23],
                },
                "tree_points": {
                    "file_path": "/runs/exec-m7/exec-m7_tree_points.geojson",
                    "format": "application/geo+json",
                },
                "plugin_output": {
                    "file_path": "/runs/exec-m7/exec-m7_plugin_output.json",
                    "format": "application/json",
                },
            })
            .to_string(),
            created_at: "2026-09-21T09:15:00Z".into(),
        };

        let rows = flatten_plugin_run(&tree_run);
        assert_eq!(rows.len(), 7);
        let row_of = |name: &str| rows.iter().find(|r| r.metric == name).unwrap();
        assert_eq!(row_of("tree_count").unit.as_deref(), Some("items"));
        assert_eq!(row_of("tree_count").value, Some(42.0));
        assert_eq!(row_of("avg_confidence").unit, None);
        assert_eq!(
            row_of("removed_low_confidence").unit.as_deref(),
            Some("items")
        );
        assert_eq!(row_of("trees_outside_aoi").unit.as_deref(), Some("items"));
        assert_eq!(row_of("analysis_area_m2").unit.as_deref(), Some("m²"));
        assert_eq!(row_of("tree_density").unit.as_deref(), Some("trees/ha"));
        assert_eq!(row_of("tree_density_unit").value, None);
        assert_eq!(
            row_of("tree_density_unit").text_value.as_deref(),
            Some("per_ha")
        );
        assert_eq!(
            row_of("tree_count").overlay_path.as_deref(),
            Some("/runs/exec-m7/exec-m7_detection_overlay.png")
        );
        assert_eq!(
            row_of("tree_count").output_json_path.as_deref(),
            Some("/runs/exec-m7/exec-m7_plugin_output.json")
        );

        let per_m2_rows = flatten_plugin_run(&RawPluginRun {
            metrics_json: json!({
                "tree_density": 0.0005,
                "tree_density_unit": "per_m2",
            })
            .to_string(),
            ..tree_run
        });
        assert_eq!(
            per_m2_rows
                .iter()
                .find(|r| r.metric == "tree_density")
                .and_then(|r| r.unit.as_deref()),
            Some("trees/m²")
        );
    }

    #[test]
    fn merges_plot_and_image_aggregates_without_overwriting_plot_metrics() {
        let plot_aggs = vec![IndicatorAggregate {
            indicator: "coverage_percentage".into(),
            unit: Some("%".into()),
            plots: 1,
            mean: 40.0,
            min: 40.0,
            max: 40.0,
        }];
        let image_rows = vec![
            PluginResultRow {
                image_id: "img1".into(),
                file_path: "/a.jpg".into(),
                plugin_id: "vegetation-coverage-analytics".into(),
                metric: "coverage_percentage".into(),
                unit: Some("%".into()),
                value: Some(80.0),
                text_value: None,
                created_at: "2026-01-01T00:00:00Z".into(),
                overlay_path: None,
                output_json_path: None,
            },
            PluginResultRow {
                image_id: "img1".into(),
                file_path: "/a.jpg".into(),
                plugin_id: "tree-detection-counting".into(),
                metric: "tree_count".into(),
                unit: Some("items".into()),
                value: Some(42.0),
                text_value: None,
                created_at: "2026-01-01T00:00:00Z".into(),
                overlay_path: None,
                output_json_path: None,
            },
            PluginResultRow {
                image_id: "img2".into(),
                file_path: "/b.jpg".into(),
                plugin_id: "tree-detection-counting".into(),
                metric: "tree_count".into(),
                unit: Some("items".into()),
                value: Some(58.0),
                text_value: None,
                created_at: "2026-01-01T00:00:00Z".into(),
                overlay_path: None,
                output_json_path: None,
            },
            PluginResultRow {
                image_id: "img2".into(),
                file_path: "/b.jpg".into(),
                plugin_id: "tree-detection-counting".into(),
                metric: "tree_density_unit".into(),
                unit: None,
                value: None,
                text_value: Some("per_ha".into()),
                created_at: "2026-01-01T00:00:00Z".into(),
                overlay_path: None,
                output_json_path: None,
            },
        ];

        let merged = merge_indicator_aggregates(plot_aggs, &image_rows);
        assert_eq!(merged.len(), 2);
        let coverage = merged
            .iter()
            .find(|a| a.indicator == "coverage_percentage")
            .unwrap();
        assert_eq!(coverage.mean, 40.0);
        let tree_count = merged.iter().find(|a| a.indicator == "tree_count").unwrap();
        assert_eq!(tree_count.plots, 2);
        assert_eq!(tree_count.mean, 50.0);
        assert_eq!(tree_count.min, 42.0);
        assert_eq!(tree_count.max, 58.0);
        assert_eq!(tree_count.unit.as_deref(), Some("items"));
    }
}
