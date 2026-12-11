//! Module 11 — pure data transformations.
//!
//! # Purity
//!
//! Every function here is pure: the same input always gives the same output,
//! nothing is read from the database, the filesystem or the clock, and inputs
//! are only borrowed (`&T`, `&str`, `&[T]`) or moved in by value.

use std::collections::BTreeMap;

use serde_json::Value;

use super::models::{
    DashboardCounts, IndicatorAggregate, PlotIndicatorRow, PluginResultRow, PluginUsage,
    ProjectDashboard, RawPluginRun, SessionStat, UsageCount,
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

/// Flattens one stored run into one explorer row per supported metric.
/// Malformed metrics JSON yields no rows instead of an error. Pure.
pub fn flatten_plugin_run(run: &RawPluginRun) -> Vec<PluginResultRow> {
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
                        unit: default_unit(metric).map(str::to_string),
                        value: number,
                        text_value: text,
                        created_at: run.created_at.clone(),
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
        unit: row
            .unit
            .clone()
            .or_else(|| default_unit(&row.indicator).map(str::to_string)),
        value: row.value,
        text_value: row.text_value.clone(),
        created_at: row.created_at.clone(),
    }
}

/// Merges per-plugin image usage and plot usage into one row per plugin,
/// keeping the two counts apart and the latest run time of either. Pure.
pub fn merge_plugin_usage(
    image_usage: &[UsageCount],
    plot_usage: &[UsageCount],
) -> Vec<PluginUsage> {
    let tagged = image_usage
        .iter()
        .map(|item| (item, true))
        .chain(plot_usage.iter().map(|item| (item, false)));
    let merged = tagged.fold(
        BTreeMap::<&str, (usize, usize, Option<&str>)>::new(),
        |mut acc, (item, is_image)| {
            let entry = acc.entry(item.plugin_id.as_str()).or_insert((0, 0, None));
            if is_image {
                entry.0 += item.count;
            } else {
                entry.1 += item.count;
            }
            if let Some(ts) = item.last_run_at.as_deref() {
                if entry.2.is_none_or(|prev| ts > prev) {
                    entry.2 = Some(ts);
                }
            }
            acc
        },
    );
    merged
        .into_iter()
        .map(|(plugin_id, (images, plots, last_run_at))| PluginUsage {
            plugin_id: plugin_id.to_string(),
            images,
            plots,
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
        plugin_results: counts.image_plugin_results + counts.plot_plugin_runs,
        image_plugin_results: counts.image_plugin_results,
        plot_plugin_runs: counts.plot_plugin_runs,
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
    fn merge_plugin_usage_keeps_image_and_plot_counts_apart() {
        let usage = |id: &str, count: usize, at: Option<&str>| UsageCount {
            plugin_id: id.to_string(),
            count,
            last_run_at: at.map(str::to_string),
        };
        let merged = merge_plugin_usage(
            &[usage("a", 2, Some("2026-01-02")), usage("b", 1, None)],
            &[
                usage("a", 3, Some("2026-01-05")),
                usage("c", 4, Some("2026-01-01")),
            ],
        );
        assert_eq!(
            merged,
            vec![
                PluginUsage {
                    plugin_id: "a".into(),
                    images: 2,
                    plots: 3,
                    last_run_at: Some("2026-01-05".into()),
                },
                PluginUsage {
                    plugin_id: "b".into(),
                    images: 1,
                    plots: 0,
                    last_run_at: None,
                },
                PluginUsage {
                    plugin_id: "c".into(),
                    images: 0,
                    plots: 4,
                    last_run_at: Some("2026-01-01".into()),
                },
            ]
        );
    }

    #[test]
    fn assembles_dashboard_without_a_database() {
        let counts = DashboardCounts {
            sessions: 2,
            images: 10,
            geotagged_images: 8,
            plots: 3,
            image_plugin_results: 3,
            plot_plugin_runs: 1,
            plot_area_m2: 50_000.0,
        };
        let dashboard = build_dashboard_from_parts("p1", counts, Vec::new(), Vec::new(), None);
        assert_eq!(dashboard.project_id, "p1");
        assert_eq!(dashboard.sessions, 2);
        assert_eq!(dashboard.geotagged_images, 8);
        assert_eq!(dashboard.plot_area_ha, 5.0);
        assert_eq!(dashboard.plugin_results, 4);
        assert_eq!(dashboard.image_plugin_results, 3);
        assert_eq!(dashboard.plot_plugin_runs, 1);
        assert!(dashboard.latest_comparison.is_none());
    }
}
