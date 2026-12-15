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
use super::transform::{
    build_dashboard_from_parts, flatten_plugin_runs, merge_plugin_result_rows, merge_plugin_usage,
    plot_indicator_to_result_row, with_dashboard_details,
};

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
        image_plugin_results: repository.count_plugin_results(project_id)?,
        plot_plugin_runs: repository.count_plot_plugin_runs(project_id)?,
        plot_area_m2,
    };
    let plugins = merge_plugin_usage(
        &repository.list_plugin_usage(project_id)?,
        &repository.list_plot_plugin_usage(project_id)?,
    );
    let comparisons = repository.list_comparisons(project_id, 50)?;
    let latest_comparison = comparisons.first().cloned();
    let session_stats = repository.list_session_stats(project_id)?;
    let plot_indicators = repository.list_plot_indicator_rows(project_id)?;
    let base = build_dashboard_from_parts(
        project_id,
        counts,
        repository.list_indicator_aggregates(project_id)?,
        plugins,
        latest_comparison,
    );
    Ok(with_dashboard_details(
        base,
        session_stats,
        plot_indicators,
        comparisons,
    ))
}

/// Flattens all stored plugin outputs (both image runs and plot/AOI runs) into
/// explorer rows, newest first. Impure (reads).
pub fn list_plugin_results(
    conn: &Connection,
    project_id: &str,
    limit: usize,
) -> Result<Vec<PluginResultRow>, Module11Error> {
    let repository = DashboardRepository::new(conn);
    let image_rows = flatten_plugin_runs(&repository.list_raw_plugin_runs(project_id, limit)?);
    let plot_rows: Vec<PluginResultRow> = repository
        .list_plot_indicator_rows(project_id)?
        .iter()
        .map(plot_indicator_to_result_row)
        .collect();
    Ok(merge_plugin_result_rows(image_rows, plot_rows, limit))
}
