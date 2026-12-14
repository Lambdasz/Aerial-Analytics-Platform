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

#[cfg(test)]
mod tests {
    use super::*;

    fn indicator(plot: &str, value: Option<f64>, text: Option<&str>) -> PlotIndicatorRow {
        PlotIndicatorRow {
            plot: plot.into(),
            plugin: "vegetation-coverage-analytics".into(),
            execution_id: Some("exec-1".into()),
            indicator: "coverage_percentage".into(),
            unit: Some("%".into()),
            value,
            text_value: text.map(str::to_string),
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    fn plot(name: &str) -> PlotRecord {
        PlotRecord {
            id: format!("id-{name}"),
            project_id: Some("p1".into()),
            session_id: None,
            name: name.into(),
            geometry: json!({ "type": "Polygon", "coordinates": [] }),
            source_aoi_id: None,
            area_m2: 20_000.0,
            area_ha: 2.0,
            perimeter_m: 600.0,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn csv_cells_escape_quotes_and_commas() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("two\nlines"), "\"two\nlines\"");
    }

    #[test]
    fn formats_one_csv_row() {
        let grouped = group_plugin_results_for_csv(&[indicator("Plot, A", Some(40.0), None)], &[]);
        assert_eq!(
            format_export_csv_row(&grouped[0]),
            "1,plot,\"Plot, A\",vegetation-coverage-analytics,coverage_percentage,%,40,,2026-01-01T00:00:00Z\n"
        );
    }

    #[test]
    fn csv_document_is_header_plus_rows() {
        assert_eq!(format_plot_indicators_csv(&[]), PLOT_INDICATOR_CSV_HEADER);
        let mut second = indicator("B", None, Some("medium"));
        second.execution_id = Some("exec-2".into());
        second.created_at = "2026-01-02T00:00:00Z".into();
        let csv = format_plot_indicators_csv(&[indicator("A", Some(1.0), None), second]);
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.lines().nth(1).unwrap().starts_with("1,plot,A,"));
        assert!(csv.lines().nth(2).unwrap().starts_with("2,plot,B,"));
        assert!(csv.lines().nth(2).unwrap().contains("medium"));
    }

    #[test]
    fn groups_plot_and_image_runs_by_execution_no() {
        let mut p1_a = indicator("Plot 1", Some(42.0), None);
        p1_a.execution_id = Some("exec-a".into());
        p1_a.indicator = "coverage_percentage".into();

        let mut p1_b = indicator("Plot 1", Some(1200.0), None);
        p1_b.execution_id = Some("exec-a".into());
        p1_b.indicator = "vegetated_area_m2".into();
        p1_b.unit = Some("m2".into());

        let img_run = RawPluginRun {
            image_id: "img-1".into(),
            file_path: "/library/drone_01.jpg".into(),
            plugin_id: "rgb-vegetation-detection".into(),
            execution_id: Some("exec-b".into()),
            metrics_json: json!({
                "coverage_percentage": 68.5,
                "vegetation_pixels": 900,
                "status": "healthy"
            })
            .to_string(),
            created_at: "2026-01-03T00:00:00Z".into(),
        };

        let grouped = group_plugin_results_for_csv(&[p1_a, p1_b], &[img_run]);
        assert_eq!(grouped.len(), 5);
        assert_eq!(grouped[0].execution_no, 1);
        assert_eq!(grouped[1].execution_no, 1);
        assert_eq!(grouped[0].source, "plot");
        assert_eq!(grouped[1].source, "plot");

        assert_eq!(grouped[2].execution_no, 2);
        assert_eq!(grouped[3].execution_no, 2);
        assert_eq!(grouped[4].execution_no, 2);
        assert_eq!(grouped[2].source, "image");
        assert_eq!(grouped[2].target, "drone_01.jpg");
    }

    #[test]
    fn sorts_plots_by_name() {
        let names: Vec<String> = sort_plots_by_name(vec![plot("b"), plot("a"), plot("c")])
            .into_iter()
            .map(|plot| plot.name)
            .collect();
        assert_eq!(names, ["a", "b", "c"]);
    }

    #[test]
    fn builds_feature_collection() {
        let collection = build_plots_geojson(&[plot("A")]);
        assert_eq!(collection["type"], "FeatureCollection");
        assert_eq!(collection["features"][0]["type"], "Feature");
        assert_eq!(collection["features"][0]["properties"]["name"], "A");
        assert_eq!(collection["features"][0]["properties"]["area_ha"], 2.0);
    }

    #[test]
    fn snapshot_uses_the_given_timestamp() {
        let dashboard = super::super::transform::build_dashboard_from_parts(
            "p1",
            super::super::models::DashboardCounts {
                sessions: 0,
                images: 0,
                geotagged_images: 0,
                plots: 0,
                image_plugin_results: 0,
                plot_plugin_runs: 0,
                plot_area_m2: 0.0,
            },
            Vec::new(),
            Vec::new(),
            None,
        );
        let snapshot = build_dashboard_snapshot(&dashboard, &[], &[], "2026-01-01T00:00:00.000Z");
        assert_eq!(snapshot["exported_at"], "2026-01-01T00:00:00.000Z");
        assert_eq!(snapshot["dashboard"]["projectId"], "p1");
        assert_eq!(snapshot["images"], json!([]));
    }

    #[test]
    fn formats_image_metadata_csv_with_gps_and_quality() {
        let row = ImageMetadataRow {
            id: "img-1".into(),
            project_name: "Kebun Utara".into(),
            session_id: "s-1".into(),
            session_name: "Flight A".into(),
            filename: "DJI_0001.JPG".into(),
            captured_at: Some("2026-03-01T08:00:00Z".into()),
            latitude: Some(-1.234567),
            longitude: Some(116.876543),
            gps_altitude_m: Some(120.5),
            relative_altitude_m: Some(85.0),
            heading_deg: Some(180.25),
            gsd_m: Some(0.025),
            gsd_source: Some("exif".into()),
            width: Some(4000),
            height: Some(3000),
            format: Some("jpeg".into()),
            make: Some("DJI".into()),
            camera_model: Some("FC3411".into()),
            focal_length_mm: Some(8.4),
            focal_length_35mm: Some(24),
            blur_score: Some(245.5),
            is_blurry: Some(false),
            exposure_status: Some("normal".into()),
            analysis_ready: Some(true),
        };
        let csv = format_image_metadata_csv(std::slice::from_ref(&row));
        assert!(csv.starts_with("project,session,filename,captured_at,latitude,longitude,"));
        assert!(csv.contains("Kebun Utara,Flight A,DJI_0001.JPG,2026-03-01T08:00:00Z,-1.234567,116.876543,120.50,85.00,180.25,0.025000,exif,4000,3000,jpeg,DJI,FC3411,8.40,24,245.50,false,normal,true\n"));

        let subset = vec![
            "project".to_string(),
            "filename".to_string(),
            "is_blurry".to_string(),
        ];
        let filtered = format_image_metadata_csv_columns(&[row], Some(&subset));
        assert_eq!(
            filtered,
            "project,filename,is_blurry\nKebun Utara,DJI_0001.JPG,false\n"
        );
    }

    #[test]
    fn builds_export_file_names() {
        assert_eq!(
            build_export_filename("plots", "20260101-000000", "geojson"),
            "plots_20260101-000000.geojson"
        );
    }
}
