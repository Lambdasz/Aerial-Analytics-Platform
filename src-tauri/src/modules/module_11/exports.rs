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
    build_dashboard_snapshot, build_plots_geojson, filter_export_metric_rows,
    format_export_csv_columns, format_image_metadata_csv_columns, group_plugin_results_for_csv,
    sort_plots_by_name,
};
use super::io::{now_iso_utc, write_text_file, write_timestamped_file};
use super::models::{Module11Error, PluginExportFilter};
use super::repository::DashboardRepository;
use super::transform::MAX_RESULT_LIMIT;

/// Renders all plugin outputs (plot indicators + image plugin runs) as a
/// grouped CSV string without writing to disk. Impure (DB read only).
pub fn render_plot_indicators_csv(
    conn: &Connection,
    project_id: &str,
    columns: Option<&[String]>,
    filter: Option<&PluginExportFilter>,
) -> Result<String, String> {
    build_csv_text(conn, project_id, columns, filter).map_err(|error| error.to_string())
}

fn build_csv_text(
    conn: &Connection,
    project_id: &str,
    columns: Option<&[String]>,
    filter: Option<&PluginExportFilter>,
) -> Result<String, Module11Error> {
    let repository = DashboardRepository::new(conn);
    let plot_rows = repository.list_plot_indicator_rows(project_id)?;
    let image_runs = repository.list_raw_plugin_runs(project_id, MAX_RESULT_LIMIT)?;
    let grouped = filter_export_metric_rows(
        group_plugin_results_for_csv(&plot_rows, &image_runs),
        filter,
    );
    Ok(format_export_csv_columns(&grouped, columns))
}

/// Writes all plugin outputs as CSV. If `output_path` is provided, writes
/// directly there; otherwise writes a timestamped file inside `dir`.
pub fn write_plot_indicators_csv_to(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    output_path: Option<&Path>,
    columns: Option<&[String]>,
    filter: Option<&PluginExportFilter>,
) -> Result<PathBuf, String> {
    let csv =
        build_csv_text(conn, project_id, columns, filter).map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => write_text_file(path, &csv),
        None => write_timestamped_file(dir, "plugin_results", "csv", &csv),
    }
    .map_err(|error| error.to_string())
}

/// Writes plot and plugin indicators as CSV. Returns the written path.
pub fn write_plot_indicators_csv(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    write_plot_indicators_csv_to(conn, project_id, dir, None, None, None)
}

/// Renders the project's plots as pretty GeoJSON without writing to disk.
pub fn render_plots_geojson(conn: &Connection, project_id: &str) -> Result<String, String> {
    build_geojson_text(conn, project_id).map_err(|error| error.to_string())
}

fn build_geojson_text(conn: &Connection, project_id: &str) -> Result<String, Module11Error> {
    let plots = sort_plots_by_name(DashboardRepository::new(conn).list_plots(project_id)?);
    Ok(serde_json::to_string_pretty(&build_plots_geojson(&plots))?)
}

/// Writes the project's plots as GeoJSON to `output_path` or a timestamped
/// file inside `dir`.
pub fn write_plots_geojson_to(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    output_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let text = build_geojson_text(conn, project_id).map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => write_text_file(path, &text),
        None => write_timestamped_file(dir, "plots", "geojson", &text),
    }
    .map_err(|error| error.to_string())
}

/// Writes the project's plots as GeoJSON, sorted by name. Returns the written
/// path.
pub fn write_plots_geojson(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    write_plots_geojson_to(conn, project_id, dir, None)
}

/// Renders per-image metadata and Module 1 quality-check results as CSV
/// without writing to disk. Impure (DB read only).
pub fn render_image_metadata_csv(
    conn: &Connection,
    project_id: &str,
    columns: Option<&[String]>,
) -> Result<String, String> {
    build_image_metadata_csv_text(conn, project_id, columns).map_err(|error| error.to_string())
}

fn build_image_metadata_csv_text(
    conn: &Connection,
    project_id: &str,
    columns: Option<&[String]>,
) -> Result<String, Module11Error> {
    let rows = DashboardRepository::new(conn).list_image_metadata(project_id)?;
    Ok(format_image_metadata_csv_columns(&rows, columns))
}

/// Writes per-image metadata and Module 1 quality-check results as CSV to
/// `output_path` or a timestamped file inside `dir`.
pub fn write_image_metadata_csv_to(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    output_path: Option<&Path>,
    columns: Option<&[String]>,
) -> Result<PathBuf, String> {
    let csv = build_image_metadata_csv_text(conn, project_id, columns)
        .map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => write_text_file(path, &csv),
        None => write_timestamped_file(dir, "image_metadata", "csv", &csv),
    }
    .map_err(|error| error.to_string())
}

/// Writes per-image metadata and Module 1 quality-check results as CSV.
pub fn write_image_metadata_csv(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    write_image_metadata_csv_to(conn, project_id, dir, None, None)
}

/// Renders the dashboard snapshot as pretty JSON without writing to disk.
pub fn render_dashboard_json(conn: &Connection, project_id: &str) -> Result<String, String> {
    build_snapshot_text(conn, project_id).map_err(|error| error.to_string())
}

fn build_snapshot_text(conn: &Connection, project_id: &str) -> Result<String, Module11Error> {
    let dashboard = build_project_dashboard(conn, project_id)?;
    let results = list_plugin_results(conn, project_id, MAX_RESULT_LIMIT)?;
    let images = DashboardRepository::new(conn).list_image_metadata(project_id)?;
    let snapshot = build_dashboard_snapshot(&dashboard, &results, &images, &now_iso_utc());
    Ok(serde_json::to_string_pretty(&snapshot)?)
}

/// Writes the dashboard snapshot to `output_path` or a timestamped file
/// inside `dir`.
pub fn write_dashboard_json_to(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
    output_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let text = build_snapshot_text(conn, project_id).map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => write_text_file(path, &text),
        None => write_timestamped_file(dir, "dashboard", "json", &text),
    }
    .map_err(|error| error.to_string())
}

/// Writes the dashboard plus explorer rows as a JSON snapshot.
pub fn write_dashboard_json(
    conn: &Connection,
    project_id: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    write_dashboard_json_to(conn, project_id, dir, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::Value;

    #[test]
    fn writers_produce_files() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("exports-test.db")).unwrap();
        crate::modules::module_09::plots::migrate_plot_schema(&conn).unwrap();
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn).unwrap();
        crate::modules::module_01::test_support::init_baseline_schema_for_rusqlite_tests(&conn)
            .unwrap();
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
            .starts_with("execution_no,source,target,"));

        let geojson = write_plots_geojson(&conn, "p1", dir.path()).unwrap();
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&geojson).unwrap()).unwrap();
        assert_eq!(parsed["type"], "FeatureCollection");

        let images_csv = write_image_metadata_csv(&conn, "p1", dir.path()).unwrap();
        assert!(images_csv.exists());
        assert!(std::fs::read_to_string(&images_csv)
            .unwrap()
            .starts_with("project,session,filename,"));

        let snapshot = write_dashboard_json(&conn, "p1", dir.path()).unwrap();
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(parsed["dashboard"]["projectId"], "p1");
        assert!(parsed["images"].is_array());
    }
}
