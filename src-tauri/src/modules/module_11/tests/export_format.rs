use serde_json::json;

use crate::modules::module_09::plots::PlotRecord;
use crate::modules::module_11::export_format::{
    build_dashboard_snapshot, build_export_filename, build_plots_geojson, csv_cell,
    format_export_csv_row, format_image_metadata_csv, format_image_metadata_csv_columns,
    format_plot_indicators_csv, group_plugin_results_for_csv, sort_plots_by_name,
    PLOT_INDICATOR_CSV_HEADER,
};
use crate::modules::module_11::models::{
    DashboardCounts, ImageMetadataRow, PlotIndicatorRow, RawPluginRun,
};
use crate::modules::module_11::transform::build_dashboard_from_parts;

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
    let dashboard = build_dashboard_from_parts(
        "p1",
        DashboardCounts {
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
