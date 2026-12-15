use diesel::prelude::*;
use serde_json::{json, Map, Value};

use super::models::NewPluginImageResult;
use super::schema::plugin_image_result;
use super::{ImagePluginResult, ResultStore, StoredArtifact};

/// Optional lookup used by tests.
fn first(store: &ResultStore, image_id: &str) -> Option<ImagePluginResult> {
    store.latest_for_image(image_id).ok()?.into_iter().next()
}

#[test]
fn upsert_replaces_previous_run_metrics() {
    let store = ResultStore::in_memory();
    store
        .upsert_result(
            "img-1",
            Some("s-1"),
            "vegetation-coverage-analytics",
            Some("exec-1"),
            &json!({ "coverage_percentage": 43.1, "classification": "medium" }),
            &json!({ "vegetation_mask": { "file_path": "/tmp/m.png", "format": "image/png" } }),
        )
        .unwrap();
    let stored = first(&store, "img-1").unwrap();
    assert_eq!(stored.metrics["classification"], "medium");

    store
        .upsert_result(
            "img-1",
            Some("s-1"),
            "vegetation-coverage-analytics",
            Some("exec-2"),
            &json!({ "coverage_percentage": 51.7 }),
            &json!({}),
        )
        .unwrap();
    let listed = store.latest_for_image("img-1").unwrap();
    assert_eq!(listed.len(), 1, "one row per image+plugin");
    assert_eq!(listed[0].execution_id.as_deref(), Some("exec-2"));
    assert_eq!(listed[0].metrics["coverage_percentage"], 51.7);
}

#[test]
fn metric_lookup_prefers_earlier_keys() {
    let store = ResultStore::in_memory();
    store
        .upsert_result(
            "img-1",
            None,
            "vegetation-coverage-analytics",
            None,
            &json!({ "coverage_percentage": 40.0 }),
            &json!({}),
        )
        .unwrap();
    store
        .upsert_result(
            "img-1",
            None,
            "vegetation-condition-analysis",
            None,
            &json!({ "vegetation_coverage_pct": 44.0 }),
            &json!({}),
        )
        .unwrap();

    let found = store
        .latest_metric("img-1", &["coverage_percentage", "vegetation_coverage_pct"])
        .unwrap()
        .unwrap();
    assert!((found.0 - 40.0).abs() < 1e-9);
    assert_eq!(found.1, "vegetation-coverage-analytics");

    let fallback = store.latest_metric("img-1", &["missing_key"]).unwrap();
    assert!(fallback.is_none());
}

#[test]
fn artifact_lookup_filters_by_format_and_key() {
    let store = ResultStore::in_memory();
    store
        .upsert_result(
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
    let mask = store
        .latest_artifact("img-1", &["vegetation_mask"], "image/")
        .unwrap()
        .unwrap();
    assert_eq!(mask, "/tmp/mask.png");
    assert!(store
        .latest_artifact("img-1", &["vegetation_mask"], "application/")
        .unwrap()
        .is_none());
}

#[test]
fn delete_removes_rows() {
    let store = ResultStore::in_memory();
    store
        .upsert_result("img-1", None, "p", None, &json!({}), &json!({}))
        .unwrap();
    assert_eq!(store.delete_for_image("img-1").unwrap(), 1);
    assert!(store.latest_for_image("img-1").unwrap().is_empty());
}

#[test]
fn artifact_lookup_for_plugin_ignores_same_key_from_other_plugins() {
    let store = ResultStore::in_memory();
    store
        .upsert_result(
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
    store
        .upsert_result(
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

    let found = store
        .latest_artifact_for_plugin(
            "img-1",
            "rgb-vegetation-detection",
            "vegetation_mask",
            Some("image/"),
        )
        .unwrap();
    assert_eq!(found.as_deref(), Some("/tmp/m4_mask.png"));

    assert!(store
        .latest_artifact_for_plugin("img-1", "other-plugin", "vegetation_mask", Some("image/"),)
        .unwrap()
        .is_none());

    assert!(store
        .latest_artifact_for_plugin(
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
    let store = ResultStore::in_memory();
    store
        .upsert_result(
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
    store
        .upsert_result(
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
    store
        .upsert_result(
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
    let map = store
        .stored_artifacts_for_images(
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

#[test]
fn upsert_returns_exact_plugin_row_when_multiple_plugins_exist() {
    let store = ResultStore::in_memory();
    // Seed a sibling plugin with a future timestamp so `ORDER BY created_at DESC` alone
    // would return `"plugin-b"`, proving `upsert_result` looks up `(image_id, plugin_id)`.
    store
        .with_connection(|conn| {
            let future_ts = "2099-12-31T23:59:59.999Z";
            diesel::insert_into(plugin_image_result::table)
                .values(&NewPluginImageResult {
                    id: "row-b",
                    image_id: "img-1",
                    session_id: None,
                    plugin_id: "plugin-b",
                    execution_id: Some("exec-b"),
                    metrics: r#"{"score":99}"#,
                    artifacts: "{}",
                    created_at: future_ts,
                })
                .execute(conn)?;
            Ok(())
        })
        .unwrap();

    let upserted = store
        .upsert_result(
            "img-1",
            Some("s-1"),
            "plugin-a",
            Some("exec-a"),
            &json!({ "coverage_percentage": 42.0 }),
            &json!({ "vegetation_mask": { "file_path": "/tmp/a.png", "format": "image/png" } }),
        )
        .unwrap();
    assert_eq!(upserted.plugin_id, "plugin-a");
    assert_eq!(upserted.execution_id.as_deref(), Some("exec-a"));

    let updated = store
        .upsert_result(
            "img-1",
            Some("s-1"),
            "plugin-a",
            Some("exec-a2"),
            &json!({ "coverage_percentage": 55.0 }),
            &json!({}),
        )
        .unwrap();
    assert_eq!(updated.plugin_id, "plugin-a");
    assert_eq!(updated.execution_id.as_deref(), Some("exec-a2"));
    assert_eq!(updated.metrics["coverage_percentage"], 55.0);

    // Ensure `plugin-b` remains untouched on conflict update of `(img-1, plugin-a)`.
    let latest = store.latest_for_image("img-1").unwrap();
    assert_eq!(latest.len(), 2);
    let sibling = latest.iter().find(|r| r.plugin_id == "plugin-b").unwrap();
    assert_eq!(sibling.metrics["score"], 99);
}

#[test]
fn stored_artifacts_for_images_handles_more_than_999_ids() {
    let store = ResultStore::in_memory();
    let ids: Vec<String> = (0..1050).map(|i| format!("img-{i:04}")).collect();
    store
        .with_connection(|conn| {
            conn.transaction(|tx| {
                for (i, id) in ids.iter().enumerate() {
                    let row_id = format!("row-{i:04}");
                    let artifacts_json = format!(
                        r#"{{"vegetation_mask":{{"file_path":"/tmp/{id}.png","format":"image/png"}}}}"#
                    );
                    diesel::insert_into(plugin_image_result::table)
                        .values(&NewPluginImageResult {
                            id: &row_id,
                            image_id: id,
                            session_id: None,
                            plugin_id: "rgb-vegetation-detection",
                            execution_id: None,
                            metrics: "{}",
                            artifacts: &artifacts_json,
                            created_at: "2026-12-01T00:00:00.000Z",
                        })
                        .execute(tx)?;
                }
                Ok::<_, diesel::result::Error>(())
            })?;
            Ok(())
        })
        .unwrap();

    let found = store
        .stored_artifacts_for_images(
            &ids,
            "rgb-vegetation-detection",
            "vegetation_mask",
            Some("image/"),
        )
        .unwrap();
    assert_eq!(found.len(), 1050);
    assert_eq!(found["img-1049"].file_path, "/tmp/img-1049.png");
    assert_eq!(store.all_artifacts().unwrap().len(), 1050);
}

#[test]
fn malformed_json_in_stored_row_falls_back_to_empty_object() {
    let store = ResultStore::in_memory();
    store
        .with_connection(|conn| {
            diesel::insert_into(plugin_image_result::table)
                .values(&NewPluginImageResult {
                    id: "row-bad",
                    image_id: "img-bad",
                    session_id: None,
                    plugin_id: "plugin-a",
                    execution_id: None,
                    metrics: "not-json",
                    artifacts: "not-json",
                    created_at: "2026-12-01T00:00:00.000Z",
                })
                .execute(conn)?;
            Ok(())
        })
        .unwrap();

    let rows = store.latest_for_image("img-bad").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].metrics, Value::Object(Map::new()));
    assert_eq!(rows[0].artifacts, Value::Object(Map::new()));
}

#[test]
fn legacy_compat_refuses_in_memory_rusqlite_connection() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    let err = super::migrate_result_schema(&conn).unwrap_err();
    assert!(matches!(err, super::ResultStoreError::InMemoryUnsupported));
}

#[test]
fn legacy_compat_roundtrips_via_diesel_on_tempdir_db() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("compat.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();

    super::migrate_result_schema(&conn).unwrap();
    super::upsert_result(
        &conn,
        "img-compat",
        Some("sess-1"),
        "rgb-vegetation-detection",
        Some("exec-1"),
        &json!({ "coverage_percentage": 48.5 }),
        &json!({ "vegetation_mask": { "file_path": "/tmp/compat_mask.png", "format": "image/png" } }),
    )
    .unwrap();

    let diesel_store = ResultStore::new(db_path);
    let via_diesel = diesel_store.latest_for_image("img-compat").unwrap();
    let via_compat = super::latest_for_image(&conn, "img-compat").unwrap();
    assert_eq!(via_compat.len(), 1);
    assert_eq!(via_compat, via_diesel);
    assert_eq!(
        super::latest_metric(&conn, "img-compat", &["coverage_percentage"]).unwrap(),
        Some((48.5, "rgb-vegetation-detection".to_string()))
    );
    assert_eq!(
        super::latest_artifact(&conn, "img-compat", &["vegetation_mask"], "image/").unwrap(),
        Some("/tmp/compat_mask.png".to_string())
    );
    assert_eq!(
        super::latest_artifact_for_plugin(
            &conn,
            "img-compat",
            "rgb-vegetation-detection",
            "vegetation_mask",
            Some("image/"),
        )
        .unwrap(),
        Some("/tmp/compat_mask.png".to_string())
    );
    assert_eq!(super::delete_for_image(&conn, "img-compat").unwrap(), 1);
    assert!(diesel_store
        .latest_for_image("img-compat")
        .unwrap()
        .is_empty());
}
