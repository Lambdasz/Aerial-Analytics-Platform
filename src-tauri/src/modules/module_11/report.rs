//! Module 11 — self-contained HTML report generation, as a thin pipeline.
//!
//! Produces one printable HTML file per project: summary figures, indicator
//! aggregates with inline SVG bars, plot indicators, plugin usage, temporal
//! comparisons, and the plugin result explorer. No external assets or network
//! requests, so the file can be archived or printed to PDF by the user.
//!
//! # Purity
//!
//! [`write_report`] is impure: *read → render → write*. All rendering lives in
//! the pure [`super::report_render`] module and is re-exported here.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::dashboard::{build_project_dashboard, list_plugin_results};
use super::io::{now_iso_utc, write_text_file, write_timestamped_file};
use super::models::Module11Error;
pub use super::models::PlotIndicatorRow;
pub use super::report_render::{
    html_escape, render_bar_chart, render_report_html, report_payload, ReportMeta, ReportTables,
};
pub use super::report_text::ReportLang;
use super::repository::DashboardRepository;
use super::transform::to_explorer_display_row;

/// Comparisons listed in the report.
const REPORT_COMPARISON_LIMIT: usize = 10;
/// Plugin result rows listed in the report.
const REPORT_RESULT_LIMIT: usize = 200;

/// Renders the HTML report string without writing to disk. Impure (DB read + clock).
pub fn render_report_string(
    conn: &Connection,
    project_id: &str,
    lang: ReportLang,
) -> Result<String, String> {
    build_report_html(conn, project_id, lang).map_err(|error| error.to_string())
}

/// Writes the report to `output_path` when given, or a timestamped file inside `dir`.
pub fn write_report_to(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    output_path: Option<&Path>,
    lang: ReportLang,
) -> Result<PathBuf, String> {
    let html = build_report_html(conn, project_id, lang).map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => write_text_file(path, &html),
        None => write_timestamped_file(dir, "dashboard_report", "html", &html),
    }
    .map_err(|error| error.to_string())
}

/// Writes the report for one project and returns its path.
pub fn write_report(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    lang: ReportLang,
) -> Result<PathBuf, String> {
    write_report_to(conn, project_id, dir, None, lang)
}

fn build_report_html(
    conn: &Connection,
    project_id: &str,
    lang: ReportLang,
) -> Result<String, Module11Error> {
    let repository = DashboardRepository::new(conn);
    let dashboard = build_project_dashboard(conn, project_id)?;
    let plots = repository.list_plots(project_id)?;
    let comparisons = repository.list_comparisons(project_id, REPORT_COMPARISON_LIMIT)?;
    let indicators = repository.list_plot_indicator_rows(project_id)?;
    let images = repository.list_image_metadata(project_id)?;
    let explorer_rows: Vec<(String, String, String, String)> =
        list_plugin_results(conn, project_id, REPORT_RESULT_LIMIT)?
            .iter()
            .map(to_explorer_display_row)
            .collect();

    Ok(render_report_html(
        &repository.project_name(project_id),
        &dashboard,
        ReportTables {
            plots: &plots,
            comparisons: &comparisons,
            plot_indicators: &indicators,
            result_rows: &explorer_rows,
            images: &images,
        },
        ReportMeta {
            generated_at: &now_iso_utc(),
            text: lang.text(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_09::indicators::{save_indicators, IndicatorInput};
    use crate::modules::module_09::plots::{
        insert_plot, migrate_plot_schema, polygon_from_geometry,
    };
    use crate::modules::module_11::dashboard::build_project_dashboard;
    use rusqlite::Connection;
    use serde_json::json;

    fn seeded_db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("report-test.db")).unwrap();
        crate::modules::module_01::flight_session::migrate_image_schema(&conn).unwrap();
        migrate_plot_schema(&conn).unwrap();
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn).unwrap();
        crate::modules::module_10::comparisons::migrate_comparison_schema(&conn).unwrap();
        crate::plugin_manager::result_store::migrate_result_schema(&conn).unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS project (id TEXT PRIMARY KEY, name TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project (id, name) VALUES ('p1', 'Demo & <Test>')",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS session (
                id TEXT PRIMARY KEY, project_id TEXT, name TEXT, date_start TEXT, date_end TEXT,
                status TEXT, created_at TEXT, updated_at TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session VALUES ('s1','p1','S','2026-01-01T00:00:00','2026-01-01T00:00:00','active','2026-01-01T00:00:00','2026-01-01T00:00:00')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at, heading_deg)
             VALUES ('img1','s1','/tmp/a.jpg', 1.0, 2.0, '2026-01-01T00:00:00', 0.0)",
            [],
        )
        .unwrap();
        let polygon = polygon_from_geometry(&json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [0.002, 0.0], [0.002, 0.002], [0.0, 0.002]]]
        }))
        .unwrap();
        let plot = insert_plot(&conn, Some("p1".into()), None, "Plot A", &polygon, None).unwrap();
        save_indicators(
            &conn,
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
        (dir, conn)
    }

    #[test]
    fn report_contains_sections_and_escaped_title() {
        let (_db_dir, conn) = seeded_db();
        let dir = tempfile::tempdir().unwrap();
        let path = write_report(&conn, "p1", dir.path(), ReportLang::Id).unwrap();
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
        let (_db_dir, conn) = seeded_db();
        let english = render_report_string(&conn, "p1", ReportLang::En).unwrap();
        assert!(english.contains("<html lang=\"en\">"));
        assert!(english.contains("Aerial Analytics Report"));
        assert!(english.contains("Indicator aggregates"));
        assert!(english.contains("Image metadata and quality"));
        assert!(!english.contains("Agregat indikator"));
        let indonesian = render_report_string(&conn, "p1", ReportLang::Id).unwrap();
        assert!(indonesian.contains("<html lang=\"id\">"));
        assert!(indonesian.contains("Agregat indikator"));
        assert!(indonesian.contains("Metadata dan kualitas citra"));
    }

    #[test]
    fn payload_carries_indicators() {
        let (_db_dir, conn) = seeded_db();
        let dashboard = build_project_dashboard(&conn, "p1").unwrap();
        let report = report_payload("Demo", &dashboard, &[], &[]);
        assert_eq!(report["dashboard"]["plots"], 1);
        assert_eq!(report["project"], "Demo");
    }
}
