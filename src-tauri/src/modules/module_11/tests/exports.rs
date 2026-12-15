use serde_json::Value;

use super::support::TestDb;
use crate::modules::module_11::exports::{
    write_dashboard_json, write_image_metadata_csv, write_plot_indicators_csv, write_plots_geojson,
};

#[test]
fn writers_produce_files() {
    let db = TestDb::open("exports-test.db");

    let csv = write_plot_indicators_csv(&db.conn, "p1", db.dir.path()).unwrap();
    assert!(csv.exists());
    assert!(std::fs::read_to_string(&csv)
        .unwrap()
        .starts_with("execution_no,source,target,"));

    let geojson = write_plots_geojson(&db.conn, "p1", db.dir.path()).unwrap();
    let parsed: Value = serde_json::from_str(&std::fs::read_to_string(&geojson).unwrap()).unwrap();
    assert_eq!(parsed["type"], "FeatureCollection");

    let images_csv = write_image_metadata_csv(&db.conn, "p1", db.dir.path()).unwrap();
    assert!(images_csv.exists());
    assert!(std::fs::read_to_string(&images_csv)
        .unwrap()
        .starts_with("project,session,filename,"));

    let snapshot = write_dashboard_json(&db.conn, "p1", db.dir.path()).unwrap();
    let parsed: Value = serde_json::from_str(&std::fs::read_to_string(&snapshot).unwrap()).unwrap();
    assert_eq!(parsed["dashboard"]["projectId"], "p1");
    assert!(parsed["images"].is_array());
}
