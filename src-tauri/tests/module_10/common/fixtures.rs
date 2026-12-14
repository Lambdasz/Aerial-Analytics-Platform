#![allow(dead_code, clippy::too_many_arguments)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{NaiveDate, NaiveDateTime};
use image::{Rgb, RgbImage};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::RwLock;
use uuid::Uuid;

use aerial_analytics_platform_lib::models::Image;
use aerial_analytics_platform_lib::modules::module_01::{flight_session, SessionStore};
use aerial_analytics_platform_lib::modules::module_09::{indicators, plots};
use aerial_analytics_platform_lib::modules::module_10::analysis::ImageObservation;
use aerial_analytics_platform_lib::modules::module_10::comparisons;
use aerial_analytics_platform_lib::plugin_manager::executor::ActiveJobTracker;
use aerial_analytics_platform_lib::plugin_manager::registry::PluginRegistry;
use aerial_analytics_platform_lib::plugin_manager::result_store::{self, ImagePluginResult};
use aerial_analytics_platform_lib::AppState;

/// Isolated temporary database + AppState harness (never touches production DB).
pub struct TestEnv {
    pub state: AppState,
    pub store: SessionStore,
    pub root: TempDir,
}

pub fn create_test_env() -> TestEnv {
    let root = tempfile::tempdir().expect("tempdir created");
    let db_path = root.path().join("test_aerial.db");
    let conn = Connection::open(&db_path).expect("scratch sqlite opened");
    flight_session::init_schema(&conn).expect("m1 schema");
    plots::migrate_plot_schema(&conn).expect("m9 plots");
    indicators::migrate_indicator_schema(&conn).expect("m9 indicators");
    comparisons::migrate_comparison_schema(&conn).expect("m10 comparisons");
    result_store::migrate_result_schema(&conn).expect("m2 result_store");

    let store = SessionStore::new(db_path);
    let state = AppState {
        plugins: Arc::new(RwLock::new(PluginRegistry::new())),
        jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
        state_path: None,
        db: Arc::new(Mutex::new(conn)),
        library_root: Arc::new(root.path().join("library")),
    };

    TestEnv { state, store, root }
}

pub fn dt(year: i32, month: u32, day: u32, hour: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(year, month, day)
        .and_then(|d| d.and_hms_opt(hour, 0, 0))
        .expect("valid test date")
}

pub fn write_green_ratio_png(dir: &Path, name: &str, width: u32, green_cols: u32) -> PathBuf {
    let mut img = RgbImage::new(width, 2);
    for y in 0..2 {
        for x in 0..width {
            let color = if x < green_cols {
                Rgb([0, 210, 0])
            } else {
                Rgb([200, 0, 0])
            };
            img.put_pixel(x, y, color);
        }
    }
    let path = dir.join(name);
    img.save(&path).expect("test image saved");
    path
}

pub fn insert_project(conn: &Connection, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    let now = "2026-01-01T00:00:00Z";
    conn.execute(
        "INSERT INTO project (id, name, description, created_at, updated_at) VALUES (?1, ?2, NULL, ?3, ?3)",
        params![id.to_string(), name, now],
    )
    .expect("project inserted");
    id
}

pub fn insert_session(
    conn: &Connection,
    project_id: Uuid,
    name: &str,
    date_start: &str,
    status: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    let now = "2026-01-01T00:00:00Z";
    let normalized_dt = if date_start.contains('T') {
        date_start.to_string()
    } else {
        format!("{date_start}T00:00:00")
    };
    conn.execute(
        "INSERT INTO session (id, project_id, name, date_start, date_end, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?6)",
        params![id.to_string(), project_id.to_string(), name, normalized_dt, status, now],
    )
    .expect("session inserted");
    id
}

pub fn insert_image(
    conn: &Connection,
    session_id: Uuid,
    file_path: &Path,
    captured_at: Option<&str>,
    lat: Option<f64>,
    lon: Option<f64>,
    alt_m: Option<f64>,
    analysis_ready: Option<bool>,
) -> Uuid {
    let id = Uuid::new_v4();
    conn.execute(
        "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at, gps_altitude_m, width, height, format, analysis_ready)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 600, 400, 'jpeg', ?8)",
        params![
            id.to_string(),
            session_id.to_string(),
            file_path.to_string_lossy().to_string(),
            lat,
            lon,
            captured_at,
            alt_m,
            analysis_ready.map(i32::from),
        ],
    )
    .expect("image inserted");
    id
}

pub fn upsert_tree_detection_result(
    conn: &Connection,
    image_id: Uuid,
    session_id: Uuid,
    tree_count: Value,
    execution_status: &str,
    model_name: &str,
    confidence_threshold: f64,
    area_m2: f64,
    density: f64,
    density_unit: &str,
) {
    let metrics = json!({
        "tree_count": tree_count,
        "execution_status": execution_status,
        "model_name": model_name,
        "confidence_threshold": confidence_threshold,
        "analysis_area_m2": area_m2,
        "tree_density": density,
        "tree_density_unit": density_unit,
        "avg_confidence": 0.85,
        "removed_low_confidence": 2,
        "trees_outside_aoi": 0,
    });
    result_store::upsert_result(
        conn,
        &image_id.to_string(),
        Some(&session_id.to_string()),
        "tree-detection-counting",
        Some("exec-m7"),
        &metrics,
        &json!({}),
    )
    .expect("m7 result stored");
}

pub fn make_tree_run(
    image_id: &str,
    plugin_id: &str,
    execution_status: &str,
    model_name: &str,
    confidence_threshold: f64,
    tree_count: u32,
    area_m2: f64,
    density: f64,
    density_unit: &str,
) -> ImagePluginResult {
    ImagePluginResult {
        id: Uuid::new_v4().to_string(),
        image_id: image_id.to_string(),
        session_id: Some("s-1".to_string()),
        plugin_id: plugin_id.to_string(),
        execution_id: Some("exec-test".to_string()),
        metrics: json!({
            "tree_count": tree_count,
            "execution_status": execution_status,
            "model_name": model_name,
            "confidence_threshold": confidence_threshold,
            "analysis_area_m2": area_m2,
            "tree_density": density,
            "tree_density_unit": density_unit,
        }),
        artifacts: json!({}),
        created_at: "2026-03-01T00:00:00.000Z".to_string(),
    }
}

pub fn observation_model(path: &str, day: u32, hour: u32) -> ImageObservation {
    ImageObservation::new(Uuid::new_v4(), path, dt(2026, 1, day, hour))
}

pub fn stored_image(id: Uuid, path: &str, captured_at: Option<NaiveDateTime>) -> Image {
    Image {
        id,
        session_id: Uuid::nil(),
        file_path: path.to_string(),
        location_lat: Some(-1.15),
        location_lon: Some(116.86),
        captured_at,
        gps_altitude_m: Some(120.0),
        width: Some(4000),
        height: Some(3000),
        format: Some("jpeg".to_string()),
        make: Some("DJI".to_string()),
        camera_model: Some("Mavic 3".to_string()),
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: Some(true),
        blur_score: None,
        is_blurry: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        heading_deg: None,
        footprint_bounds: None,
    }
}
