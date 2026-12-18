//! Module 11 — pure builders for the CSV, GeoJSON and JSON exports.
//!
//! # Purity
//!
//! Every function here is pure. Timestamps are passed in as arguments, so
//! the output never depends on when the function runs.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::models::{
    ExportMetricRow, ImageMetadataRow, PlotIndicatorRow, PluginExportFilter, PluginResultRow,
    ProjectDashboard, RawPluginRun,
};
use super::transform::{extract_filename, flatten_plugin_run};
use crate::modules::module_09::plots::PlotRecord;

/// Header line of the unified plugin-results CSV.
pub const PLOT_INDICATOR_CSV_HEADER: &str =
    "execution_no,source,target,plugin,indicator,unit,value,text_value,created_at\n";

/// Escapes one CSV cell (quotes doubled, wrapped when needed). Pure.
pub fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Combines plot indicator rows and image plugin runs, groups rows that belong
/// to the same execution under a 1-based `execution_no` (`1, 1, 1..., 2, 2...`),
/// and orders executions chronologically. Pure.
pub fn group_plugin_results_for_csv(
    plot_rows: &[PlotIndicatorRow],
    image_runs: &[RawPluginRun],
) -> Vec<ExportMetricRow> {
    // Each intermediate item carries an execution key `(source, target, plugin, run_key)`
    // so all metrics from one execution share the same `execution_no`.
    struct PendingRow {
        run_key: (String, String, String, String),
        source: String,
        target: String,
        plugin: String,
        indicator: String,
        unit: Option<String>,
        value: Option<f64>,
        text_value: Option<String>,
        created_at: String,
    }

    let from_plots = plot_rows.iter().map(|row| {
        let exec_key = row
            .execution_id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| row.created_at.clone());
        PendingRow {
            run_key: (
                "plot".to_string(),
                row.plot.clone(),
                row.plugin.clone(),
                exec_key,
            ),
            source: "plot".to_string(),
            target: row.plot.clone(),
            plugin: row.plugin.clone(),
            indicator: row.indicator.clone(),
            unit: row.unit.clone(),
            value: row.value,
            text_value: row.text_value.clone(),
            created_at: row.created_at.clone(),
        }
    });

    let from_images = image_runs.iter().flat_map(|run| {
        let target = extract_filename(&run.file_path).to_string();
        let exec_key = run
            .execution_id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| run.created_at.clone());
        flatten_plugin_run(run).into_iter().map(move |metric_row| {
            let run_key = (
                "image".to_string(),
                target.clone(),
                metric_row.plugin_id.clone(),
                exec_key.clone(),
            );
            PendingRow {
                run_key,
                source: "image".to_string(),
                target: target.clone(),
                plugin: metric_row.plugin_id,
                indicator: metric_row.metric,
                unit: metric_row.unit,
                value: metric_row.value,
                text_value: metric_row.text_value,
                created_at: metric_row.created_at,
            }
        })
    });

    let mut pending: Vec<PendingRow> = from_plots.chain(from_images).collect();
    pending.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.source.cmp(&right.source))
            .then_with(|| left.target.cmp(&right.target))
            .then_with(|| left.plugin.cmp(&right.plugin))
            .then_with(|| left.indicator.cmp(&right.indicator))
    });

    let (_, rows) = pending.into_iter().fold(
        (
            BTreeMap::<(String, String, String, String), usize>::new(),
            Vec::new(),
        ),
        |(mut ids, mut acc), item| {
            let next_id = ids.len() + 1;
            let execution_no = *ids.entry(item.run_key).or_insert(next_id);
            acc.push(ExportMetricRow {
                execution_no,
                source: item.source,
                target: item.target,
                plugin: item.plugin,
                indicator: item.indicator,
                unit: item.unit,
                value: item.value,
                text_value: item.text_value,
                created_at: item.created_at,
            });
            (ids, acc)
        },
    );
    rows
}

/// Column order of the plot indicator CSV export.
pub const PLOT_INDICATOR_COLUMNS: &[&str] = &[
    "execution_no",
    "source",
    "target",
    "plugin",
    "indicator",
    "unit",
    "value",
    "text_value",
    "created_at",
];

fn resolve_columns<'a>(all: &[&'a str], requested: Option<&[String]>) -> Vec<&'a str> {
    let Some(requested) = requested else {
        return all.to_vec();
    };
    let selected: Vec<&'a str> = all
        .iter()
        .copied()
        .filter(|col| requested.iter().any(|name| name == col))
        .collect();
    if selected.is_empty() {
        all.to_vec()
    } else {
        selected
    }
}

fn export_metric_cell(row: &ExportMetricRow, column: &str) -> String {
    match column {
        "execution_no" => row.execution_no.to_string(),
        "source" => csv_cell(&row.source),
        "target" => csv_cell(&row.target),
        "plugin" => csv_cell(&row.plugin),
        "indicator" => csv_cell(&row.indicator),
        "unit" => csv_cell(row.unit.as_deref().unwrap_or("")),
        "value" => row.value.map(|value| value.to_string()).unwrap_or_default(),
        "text_value" => csv_cell(row.text_value.as_deref().unwrap_or("")),
        "created_at" => csv_cell(&row.created_at),
        _ => String::new(),
    }
}

/// One grouped export row as one escaped CSV line. Pure.
pub fn format_export_csv_row(row: &ExportMetricRow) -> String {
    format_export_csv_row_columns(row, PLOT_INDICATOR_COLUMNS)
}

fn format_export_csv_row_columns(row: &ExportMetricRow, columns: &[&str]) -> String {
    let cells: Vec<String> = columns
        .iter()
        .map(|col| export_metric_cell(row, col))
        .collect();
    format!("{}\n", cells.join(","))
}

/// Filters grouped plugin export rows using the explorer's active filter. Pure.
pub fn filter_export_metric_rows(
    rows: Vec<ExportMetricRow>,
    filter: Option<&PluginExportFilter>,
) -> Vec<ExportMetricRow> {
    let Some(filter) = filter else {
        return rows;
    };
    let query = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    rows.into_iter()
        .filter(|row| {
            let plugin_ok = filter
                .plugin
                .as_deref()
                .is_none_or(|plugin| row.plugin == plugin);
            let source_ok = filter
                .source
                .as_deref()
                .is_none_or(|source| row.source == source);
            let date_ok = filter
                .since_iso
                .as_deref()
                .is_none_or(|since| row.created_at.as_str() >= since);
            let query_ok = query.as_deref().is_none_or(|needle| {
                row.target.to_lowercase().contains(needle)
                    || row.plugin.to_lowercase().contains(needle)
                    || row.indicator.to_lowercase().contains(needle)
            });
            plugin_ok && source_ok && date_ok && query_ok
        })
        .collect()
}

/// The full CSV document with only the requested columns (or all when `None`). Pure.
pub fn format_export_csv_columns(rows: &[ExportMetricRow], columns: Option<&[String]>) -> String {
    let selected = resolve_columns(PLOT_INDICATOR_COLUMNS, columns);
    let header = format!("{}\n", selected.join(","));
    std::iter::once(header)
        .chain(
            rows.iter()
                .map(|row| format_export_csv_row_columns(row, &selected)),
        )
        .collect()
}

/// The full CSV document: header, then one line per grouped row. Pure.
pub fn format_export_csv(rows: &[ExportMetricRow]) -> String {
    format_export_csv_columns(rows, None)
}

/// Convenience wrapper for plot-only CSV formatting. Pure.
pub fn format_plot_indicators_csv(rows: &[PlotIndicatorRow]) -> String {
    let grouped = group_plugin_results_for_csv(rows, &[]);
    format_export_csv(&grouped)
}

/// Sorts plots by name, matching SQL `ORDER BY name`. Pure.
///
/// The vector is moved in and moved back out, so the sort mutates a value
/// nobody else can see: the caller gives up the unsorted list and receives
/// the sorted one.
pub fn sort_plots_by_name(plots: Vec<PlotRecord>) -> Vec<PlotRecord> {
    let mut sorted = plots;
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    sorted
}

/// One plot as a GeoJSON `Feature`. Pure.
pub fn plot_to_geojson_feature(plot: &PlotRecord) -> Value {
    json!({
        "type": "Feature",
        "geometry": plot.geometry,
        "properties": {
            "name": plot.name,
            "area_m2": plot.area_m2,
            "area_ha": plot.area_ha,
            "perimeter_m": plot.perimeter_m,
        },
    })
}

/// All plots as a GeoJSON `FeatureCollection`. Pure.
pub fn build_plots_geojson(plots: &[PlotRecord]) -> Value {
    let features: Vec<Value> = plots.iter().map(plot_to_geojson_feature).collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Column order of the image metadata CSV export.
pub const IMAGE_METADATA_COLUMNS: &[&str] = &[
    "project",
    "session",
    "filename",
    "captured_at",
    "latitude",
    "longitude",
    "gps_altitude_m",
    "relative_altitude_m",
    "heading_deg",
    "gsd_m",
    "gsd_source",
    "width",
    "height",
    "format",
    "make",
    "camera_model",
    "focal_length_mm",
    "focal_length_35mm",
    "blur_score",
    "is_blurry",
    "exposure_status",
    "analysis_ready",
];

fn opt_f64(value: Option<f64>, decimals: usize) -> String {
    value
        .map(|number| format!("{number:.decimals$}"))
        .unwrap_or_default()
}

fn opt_i64(value: Option<i64>) -> String {
    value.map(|number| number.to_string()).unwrap_or_default()
}

fn opt_bool(value: Option<bool>) -> String {
    value
        .map(|flag| if flag { "true" } else { "false" }.to_string())
        .unwrap_or_default()
}

fn image_metadata_cell(row: &ImageMetadataRow, column: &str) -> String {
    match column {
        "project" => csv_cell(&row.project_name),
        "session" => csv_cell(&row.session_name),
        "filename" => csv_cell(&row.filename),
        "captured_at" => csv_cell(row.captured_at.as_deref().unwrap_or("")),
        "latitude" => opt_f64(row.latitude, 6),
        "longitude" => opt_f64(row.longitude, 6),
        "gps_altitude_m" => opt_f64(row.gps_altitude_m, 2),
        "relative_altitude_m" => opt_f64(row.relative_altitude_m, 2),
        "heading_deg" => opt_f64(row.heading_deg, 2),
        "gsd_m" => opt_f64(row.gsd_m, 6),
        "gsd_source" => csv_cell(row.gsd_source.as_deref().unwrap_or("")),
        "width" => opt_i64(row.width),
        "height" => opt_i64(row.height),
        "format" => csv_cell(row.format.as_deref().unwrap_or("")),
        "make" => csv_cell(row.make.as_deref().unwrap_or("")),
        "camera_model" => csv_cell(row.camera_model.as_deref().unwrap_or("")),
        "focal_length_mm" => opt_f64(row.focal_length_mm, 2),
        "focal_length_35mm" => opt_i64(row.focal_length_35mm),
        "blur_score" => opt_f64(row.blur_score, 2),
        "is_blurry" => opt_bool(row.is_blurry),
        "exposure_status" => csv_cell(row.exposure_status.as_deref().unwrap_or("")),
        "analysis_ready" => opt_bool(row.analysis_ready),
        _ => String::new(),
    }
}

fn format_image_metadata_csv_row_columns(row: &ImageMetadataRow, columns: &[&str]) -> String {
    let cells: Vec<String> = columns
        .iter()
        .map(|col| image_metadata_cell(row, col))
        .collect();
    format!("{}\n", cells.join(","))
}

/// Formats one image metadata and quality-check record as a CSV row. Pure.
pub fn format_image_metadata_csv_row(row: &ImageMetadataRow) -> String {
    format_image_metadata_csv_row_columns(row, IMAGE_METADATA_COLUMNS)
}

/// Full CSV document for per-image metadata with only the requested columns (or all when `None`). Pure.
pub fn format_image_metadata_csv_columns(
    rows: &[ImageMetadataRow],
    columns: Option<&[String]>,
) -> String {
    let selected = resolve_columns(IMAGE_METADATA_COLUMNS, columns);
    let header = format!("{}\n", selected.join(","));
    std::iter::once(header)
        .chain(
            rows.iter()
                .map(|row| format_image_metadata_csv_row_columns(row, &selected)),
        )
        .collect()
}

/// Full CSV document for per-image metadata and Module 1 quality-check results. Pure.
pub fn format_image_metadata_csv(rows: &[ImageMetadataRow]) -> String {
    format_image_metadata_csv_columns(rows, None)
}

/// The dashboard JSON snapshot. Pure: `exported_at` is an argument.
pub fn build_dashboard_snapshot(
    dashboard: &ProjectDashboard,
    results: &[PluginResultRow],
    images: &[ImageMetadataRow],
    exported_at: &str,
) -> Value {
    json!({
        "exported_at": exported_at,
        "dashboard": dashboard,
        "images": images,
        "plugin_results": results,
    })
}

/// `{stem}_{stamp}.{extension}`. Pure.
pub fn build_export_filename(stem: &str, stamp: &str, extension: &str) -> String {
    format!("{stem}_{stamp}.{extension}")
}
