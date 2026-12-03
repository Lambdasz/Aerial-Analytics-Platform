//! Module 11 — pure builders for the CSV, GeoJSON and JSON exports.
//!
//! # Purity
//!
//! Every function here is pure. Timestamps are passed in as arguments, so
//! the output never depends on when the function runs.

use serde_json::{json, Value};

use super::models::{PlotIndicatorRow, PluginResultRow, ProjectDashboard};
use crate::modules::module_09::plots::PlotRecord;

/// Header line of the plot indicator CSV.
pub const PLOT_INDICATOR_CSV_HEADER: &str =
    "plot,plugin,indicator,unit,value,text_value,created_at\n";

/// Escapes one CSV cell (quotes doubled, wrapped when needed). Pure.
pub fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// One plot indicator as one escaped CSV line. Pure.
pub fn format_plot_indicator_csv_row(row: &PlotIndicatorRow) -> String {
    format!(
        "{},{},{},{},{},{},{}\n",
        csv_cell(&row.plot),
        csv_cell(&row.plugin),
        csv_cell(&row.indicator),
        csv_cell(row.unit.as_deref().unwrap_or("")),
        row.value.map(|value| value.to_string()).unwrap_or_default(),
        csv_cell(row.text_value.as_deref().unwrap_or("")),
        csv_cell(&row.created_at),
    )
}

/// The full CSV document: header, then one line per row. Pure.
pub fn format_plot_indicators_csv(rows: &[PlotIndicatorRow]) -> String {
    std::iter::once(PLOT_INDICATOR_CSV_HEADER.to_string())
        .chain(rows.iter().map(format_plot_indicator_csv_row))
        .collect()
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

/// The dashboard JSON snapshot. Pure: `exported_at` is an argument.
pub fn build_dashboard_snapshot(
    dashboard: &ProjectDashboard,
    results: &[PluginResultRow],
    exported_at: &str,
) -> Value {
    json!({
        "exported_at": exported_at,
        "dashboard": dashboard,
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
        assert_eq!(
            format_plot_indicator_csv_row(&indicator("Plot, A", Some(40.0), None)),
            "\"Plot, A\",vegetation-coverage-analytics,coverage_percentage,%,40,,2026-01-01T00:00:00Z\n"
        );
    }

    #[test]
    fn csv_document_is_header_plus_rows() {
        assert_eq!(format_plot_indicators_csv(&[]), PLOT_INDICATOR_CSV_HEADER);
        let csv = format_plot_indicators_csv(&[
            indicator("A", Some(1.0), None),
            indicator("B", None, Some("medium")),
        ]);
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.lines().nth(2).unwrap().contains("medium"));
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
                plugin_results: 0,
                plot_area_m2: 0.0,
            },
            Vec::new(),
            Vec::new(),
            None,
        );
        let snapshot = build_dashboard_snapshot(&dashboard, &[], "2026-01-01T00:00:00.000Z");
        assert_eq!(snapshot["exported_at"], "2026-01-01T00:00:00.000Z");
        assert_eq!(snapshot["dashboard"]["projectId"], "p1");
    }

    #[test]
    fn builds_export_file_names() {
        assert_eq!(
            build_export_filename("plots", "20260101-000000", "geojson"),
            "plots_20260101-000000.geojson"
        );
    }
}
