//! Module 11 — dashboard queries, as thin pipelines.
//!
//! Everything here is **read-only**: the dashboard summarises what Modules 1,
//! 4-6, 9 and 10 already stored. Nothing is recomputed and no table is written.
//!
//! # Purity
//!
//! Impure (reads). Each function is *read → transform*: the
//! [`DashboardRepository`] runs the queries, and the pure functions in
//! [`super::transform`] build the result.

use rusqlite::Connection;

use super::models::DashboardCounts;
pub use super::models::{
    IndicatorAggregate, Module11Error, PluginResultRow, PluginUsage, ProjectDashboard,
};
use super::repository::DashboardRepository;
use super::transform::{build_dashboard_from_parts, flatten_plugin_runs};

/// Builds the project dashboard from stored data. Impure (reads).
pub fn build_project_dashboard(
    conn: &Connection,
    project_id: &str,
) -> Result<ProjectDashboard, Module11Error> {
    let repository = DashboardRepository::new(conn);
    let (plots, plot_area_m2) = repository.plot_totals(project_id)?;
    let counts = DashboardCounts {
        sessions: repository.count_sessions(project_id)?,
        images: repository.count_images(project_id)?,
        geotagged_images: repository.count_geotagged_images(project_id)?,
        plots,
        plugin_results: repository.count_plugin_results(project_id)?,
        plot_area_m2,
    };
    Ok(build_dashboard_from_parts(
        project_id,
        counts,
        repository.list_indicator_aggregates(project_id)?,
        repository.list_plugin_usage(project_id)?,
        repository
            .list_comparisons(project_id, 1)?
            .into_iter()
            .next(),
    ))
}

/// Flattens the stored metric objects into explorer rows, newest first.
/// Impure (reads).
pub fn list_plugin_results(
    conn: &Connection,
    project_id: &str,
    limit: usize,
) -> Result<Vec<PluginResultRow>, Module11Error> {
    let runs = DashboardRepository::new(conn).list_raw_plugin_runs(project_id, limit)?;
    Ok(flatten_plugin_runs(&runs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::json;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::modules::module_01::flight_session::migrate_image_schema(&conn).unwrap();
        crate::modules::module_09::plots::migrate_plot_schema(&conn).unwrap();
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn).unwrap();
        crate::modules::module_10::comparisons::migrate_comparison_schema(&conn).unwrap();
        crate::plugin_manager::result_store::migrate_result_schema(&conn).unwrap();

        // Minimal session + image rows without touching Module 1's schema.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS project (id TEXT PRIMARY KEY, name TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project (id, name) VALUES ('p1', 'Project')",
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
            "INSERT INTO session VALUES ('s1','p1','Session','2026-01-01T00:00:00','2026-01-01T00:00:00','active','2026-01-01T00:00:00','2026-01-01T00:00:00')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at, heading_deg)
             VALUES ('img1','s1','/tmp/a.jpg', 1.0, 2.0, '2026-01-01T00:00:00', 0.0)",
            [],
        )
        .unwrap();
        let polygon = crate::modules::module_09::plots::polygon_from_geometry(&json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [0.002, 0.0], [0.002, 0.002], [0.0, 0.002]]]
        }))
        .unwrap();
        let plot = crate::modules::module_09::plots::insert_plot(
            &conn,
            Some("p1".into()),
            None,
            "Plot A",
            &polygon,
            None,
        )
        .unwrap();
        crate::modules::module_09::indicators::save_indicators(
            &conn,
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
            &conn,
            "img1",
            Some("s1"),
            "vegetation-coverage-analytics",
            Some("exec-1"),
            &json!({ "coverage_percentage": 43.1, "classification": "medium" }),
            &json!({}),
        )
        .unwrap();
        conn
    }

    #[test]
    fn dashboard_totals_and_aggregates() {
        let conn = memory_db();
        let dashboard = build_project_dashboard(&conn, "p1").unwrap();
        assert_eq!(dashboard.sessions, 1);
        assert_eq!(dashboard.images, 1);
        assert_eq!(dashboard.geotagged_images, 1);
        assert_eq!(dashboard.plots, 1);
        assert!(dashboard.plot_area_ha > 0.0);
        assert_eq!(dashboard.plugin_results, 1);
        // Only the numeric indicator aggregates; text values are skipped.
        assert_eq!(dashboard.indicator_aggregates.len(), 1);
        let coverage = &dashboard.indicator_aggregates[0];
        assert_eq!(coverage.indicator, "coverage_percentage");
        assert!((coverage.mean - 40.0).abs() < 1e-9);
        assert_eq!(dashboard.plugins.len(), 1);
        assert_eq!(dashboard.plugins[0].images, 1);
        assert!(dashboard.latest_comparison.is_none());
    }

    #[test]
    fn explorer_rows_flatten_metrics_with_units() {
        let conn = memory_db();
        let rows = list_plugin_results(&conn, "p1", 50).unwrap();
        assert_eq!(rows.len(), 2);
        let coverage = rows
            .iter()
            .find(|row| row.metric == "coverage_percentage")
            .unwrap();
        assert_eq!(coverage.unit.as_deref(), Some("%"));
        assert_eq!(coverage.value, Some(43.1));
        assert_eq!(coverage.image_id, "img1");
        let classification = rows
            .iter()
            .find(|row| row.metric == "classification")
            .unwrap();
        assert_eq!(classification.text_value.as_deref(), Some("medium"));
        assert!(list_plugin_results(&conn, "other", 50).unwrap().is_empty());
    }
}
