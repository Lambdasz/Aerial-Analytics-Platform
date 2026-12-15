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
