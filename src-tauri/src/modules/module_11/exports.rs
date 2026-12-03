//! Module 11 — export writers (CSV, GeoJSON, JSON snapshot), as thin pipelines.
//!
//! Every writer takes the destination directory explicitly so the command
//! layer decides where exports live (`map_storage/exports/`), keeping these
//! functions testable with a tempdir.
//!
//! # Purity
//!
//! Impure: each writer is *read → format → write*. The repository reads, the
//! pure builders in [`super::export_format`] format, and
//! [`super::io::write_timestamped_file`] writes.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::dashboard::{build_project_dashboard, list_plugin_results};
pub use super::export_format::csv_cell;
use super::export_format::{
    build_dashboard_snapshot, build_plots_geojson, format_plot_indicators_csv, sort_plots_by_name,
};
use super::io::{now_iso_utc, write_timestamped_file};
use super::models::Module11Error;
use super::repository::DashboardRepository;
use super::transform::MAX_RESULT_LIMIT;

/// Writes plot indicators as CSV. Returns the written path.
pub fn write_plot_indicators_csv(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    export_plot_indicators_csv(conn, project_id, dir).map_err(|error| error.to_string())
}

fn export_plot_indicators_csv(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, Module11Error> {
    let rows = DashboardRepository::new(conn).list_plot_indicator_rows(project_id)?;
    write_timestamped_file(
        dir,
        "plot_indicators",
        "csv",
        &format_plot_indicators_csv(&rows),
    )
}

/// Writes the project's plots as GeoJSON, sorted by name. Returns the written
/// path.
pub fn write_plots_geojson(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    export_plots_geojson(conn, project_id, dir).map_err(|error| error.to_string())
}

fn export_plots_geojson(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, Module11Error> {
    let plots = sort_plots_by_name(DashboardRepository::new(conn).list_plots(project_id)?);
    let text = serde_json::to_string_pretty(&build_plots_geojson(&plots))?;
    write_timestamped_file(dir, "plots", "geojson", &text)
}

/// Writes the dashboard plus explorer rows as a JSON snapshot.
pub fn write_dashboard_json(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    export_dashboard_json(conn, project_id, dir).map_err(|error| error.to_string())
}

fn export_dashboard_json(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, Module11Error> {
    let dashboard = build_project_dashboard(conn, project_id)?;
    let results = list_plugin_results(conn, project_id, MAX_RESULT_LIMIT)?;
    let snapshot = build_dashboard_snapshot(&dashboard, &results, &now_iso_utc());
    let text = serde_json::to_string_pretty(&snapshot)?;
    write_timestamped_file(dir, "dashboard", "json", &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::Value;

    #[test]
    fn writers_produce_files() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open_in_memory().unwrap();
        crate::modules::module_09::plots::migrate_plot_schema(&conn).unwrap();
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn).unwrap();
        crate::modules::module_01::flight_session::migrate_image_schema(&conn).unwrap();
        crate::modules::module_10::comparisons::migrate_comparison_schema(&conn).unwrap();
        crate::plugin_manager::result_store::migrate_result_schema(&conn).unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS session (
                id TEXT PRIMARY KEY, project_id TEXT, name TEXT, date_start TEXT, date_end TEXT,
                status TEXT, created_at TEXT, updated_at TEXT)",
            [],
        )
        .unwrap();

        let csv = write_plot_indicators_csv(&conn, "p1", dir.path()).unwrap();
        assert!(csv.exists());
        assert!(std::fs::read_to_string(&csv)
            .unwrap()
            .starts_with("plot,plugin,"));

        let geojson = write_plots_geojson(&conn, "p1", dir.path()).unwrap();
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&geojson).unwrap()).unwrap();
        assert_eq!(parsed["type"], "FeatureCollection");

        let snapshot = write_dashboard_json(&conn, "p1", dir.path()).unwrap();
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(parsed["dashboard"]["projectId"], "p1");
    }
}
