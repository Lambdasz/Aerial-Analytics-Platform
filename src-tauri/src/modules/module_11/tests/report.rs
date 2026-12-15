use serde_json::json;

use super::support::TestDb;
use crate::modules::module_09::indicators::{save_indicators, IndicatorInput};
use crate::modules::module_09::plots::{insert_plot, polygon_from_geometry};
use crate::modules::module_11::dashboard::build_project_dashboard;
use crate::modules::module_11::report::{
    render_report_string, report_payload, write_report, ReportLang,
};

fn seeded_db() -> TestDb {
    let db = TestDb::open("report-test.db");
    db.insert_project("p1", "Demo & <Test>");
    db.insert_session("s1", "p1", "S");
    db.insert_image("img1", "s1", "/tmp/a.jpg", Some(1.0), Some(2.0));

    let polygon = polygon_from_geometry(&json!({
        "type": "Polygon",
        "coordinates": [[[0.0, 0.0], [0.002, 0.0], [0.002, 0.002], [0.0, 0.002]]]
    }))
    .unwrap();
    let plot = insert_plot(&db.conn, Some("p1".into()), None, "Plot A", &polygon, None).unwrap();
    save_indicators(
        &db.conn,
        &plot.id,
        "vegetation-coverage-analytics",
        None,
        &[IndicatorInput {
            key: "coverage_percentage".into(),
            unit: Some("%".into()),
            value: json!(40.0),
        }],
    )
    .unwrap();
    db
}

#[test]
fn report_contains_sections_and_escaped_title() {
    let db = seeded_db();
    let dir = tempfile::tempdir().unwrap();
    let path = write_report(&db.conn, "p1", dir.path(), ReportLang::Id).unwrap();
    let html = std::fs::read_to_string(&path).unwrap();
    assert!(html.contains("Laporan Aerial Analytics"));
    assert!(
        html.contains("Demo &amp; &lt;Test&gt;"),
        "title must be escaped"
    );
    assert!(html.contains("Agregat indikator"));
    assert!(html.contains("Perbandingan temporal"));
    assert!(html.contains("Hasil plugin"));
    assert!(html.contains("Metadata dan kualitas citra"));
    assert!(html.contains("a.jpg"));
    assert!(html.contains("1.000000, 2.000000"));
    assert!(!html.contains('—'), "report must not contain em dashes");
    assert!(!html.contains("<script"), "report must stay asset-free");
}

#[test]
fn report_follows_the_requested_language() {
    let db = seeded_db();
    let english = render_report_string(&db.conn, "p1", ReportLang::En).unwrap();
    assert!(english.contains("<html lang=\"en\">"));
    assert!(english.contains("Aerial Analytics Report"));
    assert!(english.contains("Indicator aggregates"));
    assert!(english.contains("Image metadata and quality"));
    assert!(!english.contains("Agregat indikator"));
    let indonesian = render_report_string(&db.conn, "p1", ReportLang::Id).unwrap();
    assert!(indonesian.contains("<html lang=\"id\">"));
    assert!(indonesian.contains("Agregat indikator"));
    assert!(indonesian.contains("Metadata dan kualitas citra"));
}

#[test]
fn payload_carries_indicators() {
    let db = seeded_db();
    let dashboard = build_project_dashboard(&db.conn, "p1").unwrap();
    let report = report_payload("Demo", &dashboard, &[], &[]);
    assert_eq!(report["dashboard"]["plots"], 1);
    assert_eq!(report["project"], "Demo");
}
