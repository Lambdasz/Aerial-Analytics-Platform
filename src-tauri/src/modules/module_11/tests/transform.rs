use serde_json::json;

use crate::modules::module_11::models::{DashboardCounts, PluginUsage, RawPluginRun, UsageCount};
use crate::modules::module_11::transform::{
    build_dashboard_from_parts, clamp_result_limit, extract_filename, flatten_plugin_run,
    flatten_plugin_runs, format_metric_value, format_signed_delta, m2_to_hectares,
    merge_plugin_usage, parse_metric_value, to_explorer_display_row,
};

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
