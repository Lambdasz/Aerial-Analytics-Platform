use super::*;
use serde_json::json;

/// Optional lookup used by tests.
fn first(conn: &Connection, image_id: &str) -> Option<ImagePluginResult> {
    latest_for_image(conn, image_id).ok()?.into_iter().next()
}

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    migrate_result_schema(&conn).unwrap();
    conn
}

#[test]
fn upsert_replaces_previous_run_metrics() {
    let conn = memory_db();
    upsert_result(
        &conn,
        "img-1",
        Some("s-1"),
        "vegetation-coverage-analytics",
        Some("exec-1"),
        &json!({ "coverage_percentage": 43.1, "classification": "medium" }),
        &json!({ "vegetation_mask": { "file_path": "/tmp/m.png", "format": "image/png" } }),
    )
    .unwrap();
    let stored = first(&conn, "img-1").unwrap();
    assert_eq!(stored.metrics["classification"], "medium");

    upsert_result(
        &conn,
        "img-1",
        Some("s-1"),
        "vegetation-coverage-analytics",
        Some("exec-2"),
        &json!({ "coverage_percentage": 51.7 }),
        &json!({}),
    )
    .unwrap();
    let listed = latest_for_image(&conn, "img-1").unwrap();
    assert_eq!(listed.len(), 1, "one row per image+plugin");
    assert_eq!(listed[0].execution_id.as_deref(), Some("exec-2"));
    assert_eq!(listed[0].metrics["coverage_percentage"], 51.7);
}

#[test]
fn metric_lookup_prefers_earlier_keys() {
    let conn = memory_db();
    upsert_result(
        &conn,
        "img-1",
        None,
        "vegetation-coverage-analytics",
        None,
        &json!({ "coverage_percentage": 40.0 }),
        &json!({}),
    )
    .unwrap();
    upsert_result(
        &conn,
        "img-1",
        None,
        "vegetation-condition-analysis",
        None,
        &json!({ "vegetation_coverage_pct": 44.0 }),
        &json!({}),
    )
    .unwrap();

    let found = latest_metric(
        &conn,
        "img-1",
        &["coverage_percentage", "vegetation_coverage_pct"],
    )
    .unwrap()
    .unwrap();
    assert!((found.0 - 40.0).abs() < 1e-9);
    assert_eq!(found.1, "vegetation-coverage-analytics");

    let fallback = latest_metric(&conn, "img-1", &["missing_key"]).unwrap();
    assert!(fallback.is_none());
}

#[test]
fn artifact_lookup_filters_by_format_and_key() {
    let conn = memory_db();
    upsert_result(
        &conn,
        "img-1",
        None,
        "rgb-vegetation-detection",
        None,
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/mask.png", "format": "image/png" },
            "detection_overlay": { "file_path": "/tmp/overlay.png", "format": "image/png" },
        }),
    )
    .unwrap();
    let mask = latest_artifact(&conn, "img-1", &["vegetation_mask"], "image/")
        .unwrap()
        .unwrap();
    assert_eq!(mask, "/tmp/mask.png");
    assert!(
        latest_artifact(&conn, "img-1", &["vegetation_mask"], "application/")
            .unwrap()
            .is_none()
    );
}

#[test]
fn delete_removes_rows() {
    let conn = memory_db();
    upsert_result(&conn, "img-1", None, "p", None, &json!({}), &json!({})).unwrap();
    assert_eq!(delete_for_image(&conn, "img-1").unwrap(), 1);
    assert!(latest_for_image(&conn, "img-1").unwrap().is_empty());
}

#[test]
fn artifact_lookup_for_plugin_ignores_same_key_from_other_plugins() {
    let conn = memory_db();
    upsert_result(
        &conn,
        "img-1",
        None,
        "rgb-vegetation-detection",
        Some("exec-m4"),
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/m4_mask.png", "format": "image/png" }
        }),
    )
    .unwrap();
    upsert_result(
        &conn,
        "img-1",
        None,
        "vegetation-coverage-analytics",
        Some("exec-m5"),
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/m5_echo_mask.png", "format": "image/png" }
        }),
    )
    .unwrap();

    let found = latest_artifact_for_plugin(
        &conn,
        "img-1",
        "rgb-vegetation-detection",
        "vegetation_mask",
        Some("image/"),
    )
    .unwrap();
    assert_eq!(found.as_deref(), Some("/tmp/m4_mask.png"));

    assert!(latest_artifact_for_plugin(
        &conn,
        "img-1",
        "other-plugin",
        "vegetation_mask",
        Some("image/"),
    )
    .unwrap()
    .is_none());

    assert!(latest_artifact_for_plugin(
        &conn,
        "img-1",
        "rgb-vegetation-detection",
        "vegetation_mask",
        Some("application/"),
    )
    .unwrap()
    .is_none());
}

#[test]
fn stored_artifacts_for_images_batches_lookup_across_multiple_images() {
    let conn = memory_db();
    upsert_result(
        &conn,
        "img-1",
        None,
        "rgb-vegetation-detection",
        None,
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/m4_1.png", "format": "image/png" }
        }),
    )
    .unwrap();
    upsert_result(
        &conn,
        "img-2",
        None,
        "vegetation-coverage-analytics",
        None,
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/m5_2.png", "format": "image/png" }
        }),
    )
    .unwrap();
    upsert_result(
        &conn,
        "img-3",
        None,
        "rgb-vegetation-detection",
        None,
        &json!({}),
        &json!({
            "vegetation_mask": { "file_path": "/tmp/m4_3.png", "format": "image/png" }
        }),
    )
    .unwrap();

    let ids = vec![
        "img-1".to_string(),
        "img-2".to_string(),
        "img-3".to_string(),
    ];
    let map = stored_artifacts_for_images(
        &conn,
        &ids,
        "rgb-vegetation-detection",
        "vegetation_mask",
        Some("image/"),
    )
    .unwrap();

    assert_eq!(map.len(), 2);
    assert_eq!(
        map.get("img-1"),
        Some(&StoredArtifact {
            file_path: "/tmp/m4_1.png".to_string(),
            format: "image/png".to_string(),
        })
    );
    assert_eq!(
        map.get("img-3"),
        Some(&StoredArtifact {
            file_path: "/tmp/m4_3.png".to_string(),
            format: "image/png".to_string(),
        })
    );
    assert!(!map.contains_key("img-2"));
}
