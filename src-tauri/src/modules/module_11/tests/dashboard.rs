use serde_json::json;

use super::support::TestDb;
use crate::modules::module_11::dashboard::{build_project_dashboard, list_plugin_results};

fn seeded_db() -> TestDb {
    let db = TestDb::open("dashboard-test.db");
    db.insert_project("p1", "Project");
    db.insert_session("s1", "p1", "Session");
    db.insert_image("img1", "s1", "/tmp/a.jpg", Some(1.0), Some(2.0));

    let polygon = crate::modules::module_09::plots::polygon_from_geometry(&json!({
        "type": "Polygon",
        "coordinates": [[[0.0, 0.0], [0.002, 0.0], [0.002, 0.002], [0.0, 0.002]]]
    }))
    .unwrap();
    let plot = crate::modules::module_09::plots::insert_plot(
        &db.conn,
        Some("p1".into()),
        None,
        "Plot A",
        &polygon,
        None,
    )
    .unwrap();
    crate::modules::module_09::indicators::save_indicators(
        &db.conn,
        &plot.id,
        "vegetation-coverage-analytics",
        None,
        &[
            crate::modules::module_09::indicators::IndicatorInput {
                key: "coverage_percentage".into(),
                unit: Some("%".into()),
                value: json!(40.0),
            },
            crate::modules::module_09::indicators::IndicatorInput {
                key: "classification".into(),
                unit: None,
                value: json!("medium"),
            },
        ],
    )
    .unwrap();
    crate::plugin_manager::result_store::upsert_result(
        &db.conn,
        "img1",
        Some("s1"),
        "vegetation-coverage-analytics",
        Some("exec-1"),
        &json!({ "coverage_percentage": 43.1, "classification": "medium" }),
        &json!({}),
    )
    .unwrap();
    db
}

#[test]
fn dashboard_totals_and_aggregates() {
    let db = seeded_db();
    let dashboard = build_project_dashboard(&db.conn, "p1").unwrap();
    assert_eq!(dashboard.sessions, 1);
    assert_eq!(dashboard.images, 1);
    assert_eq!(dashboard.geotagged_images, 1);
    assert_eq!(dashboard.plots, 1);
    assert!(dashboard.plot_area_ha > 0.0);
    // 1 image plugin run + 1 plot plugin run = 2 total plugin runs.
    assert_eq!(dashboard.plugin_results, 2);
    assert_eq!(dashboard.image_plugin_results, 1);
    assert_eq!(dashboard.plot_plugin_runs, 1);
    // Only the numeric indicator aggregates; text values are skipped.
    assert_eq!(dashboard.indicator_aggregates.len(), 1);
    let coverage = &dashboard.indicator_aggregates[0];
    assert_eq!(coverage.indicator, "coverage_percentage");
    assert!((coverage.mean - 40.0).abs() < 1e-9);
    assert_eq!(dashboard.plugins.len(), 1);
    // One image and one plot, counted apart (not "2 images").
    assert_eq!(dashboard.plugins[0].images, 1);
    assert_eq!(dashboard.plugins[0].plots, 1);
    assert_eq!(dashboard.session_stats.len(), 1);
    assert_eq!(dashboard.session_stats[0].images, 1);
    assert_eq!(dashboard.session_stats[0].geotagged_images, 1);
    assert_eq!(dashboard.plot_indicators.len(), 2);
    assert!(dashboard.comparisons.is_empty());
    assert!(dashboard.latest_comparison.is_none());
}

#[test]
fn explorer_rows_flatten_metrics_with_units() {
    let db = seeded_db();
    let rows = list_plugin_results(&db.conn, "p1", 50).unwrap();
    // 2 metrics from image plugin run + 2 metrics from plot indicator run.
    assert_eq!(rows.len(), 4);
    let coverage = rows
        .iter()
        .find(|row| row.image_id == "img1" && row.metric == "coverage_percentage")
        .unwrap();
    assert_eq!(coverage.unit.as_deref(), Some("%"));
    assert_eq!(coverage.value, Some(43.1));
    let plot_coverage = rows
        .iter()
        .find(|row| row.image_id == "plot:Plot A" && row.metric == "coverage_percentage")
        .unwrap();
    assert_eq!(plot_coverage.value, Some(40.0));
    let classification = rows
        .iter()
        .find(|row| row.image_id == "img1" && row.metric == "classification")
        .unwrap();
    assert_eq!(classification.text_value.as_deref(), Some("medium"));
    assert!(list_plugin_results(&db.conn, "other", 50)
        .unwrap()
        .is_empty());
}
