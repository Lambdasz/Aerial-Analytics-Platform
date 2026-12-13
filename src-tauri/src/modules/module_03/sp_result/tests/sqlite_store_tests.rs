//! Diesel ORM unit tests for the Spatial Results persistence service (`sqlite_store`).

use diesel::prelude::*;

use crate::modules::module_03::layers::layer_storage_io::get_saved_layers_for_project;
use crate::modules::module_03::orm_schema::{project, session};
use crate::modules::module_03::sp_result::sqlite_store::{
    delete_saved_spatial_result, get_saved_spatial_result, get_saved_spatial_results_scoped,
    get_saved_spatial_results_summary_scoped, save_spatial_result, update_saved_spatial_result,
};
use crate::modules::module_03::sp_result::types::{
    FeatureEdit, FieldDef, LayerDisplayMode, LayerPayload, SpatialProperties, SpatialResult,
    UpdateSpatialResultPayload,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

#[test]
fn test_spatial_result_sqlite_crud() {
    let mut conn = open_in_memory_orm_db();

    let payload = LayerPayload {
        layer_id: "res_trees_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Deteksi Pohon Kelapa Sawit".to_string(),
        display_preference: LayerDisplayMode::Point {
            color: "#2ecc40".to_string(),
            icon: "tree_marker".to_string(),
            image_url: None,
            fields: None,
        },
        spatial_results: vec![
            SpatialResult {
                source: "plugin_tree".to_string(),
                geometry: SpatialGeometry::Point {
                    coordinates: vec![116.85, -1.22],
                },
                properties: SpatialProperties::Generic(serde_json::Map::new()),
                image_url: None,
                edited_fields: None,
                extra: serde_json::Map::new(),
            },
            SpatialResult {
                source: "plugin_tree".to_string(),
                geometry: SpatialGeometry::Point {
                    coordinates: vec![116.86, -1.23],
                },
                properties: SpatialProperties::Generic(serde_json::Map::new()),
                image_url: None,
                edited_fields: None,
                extra: serde_json::Map::new(),
            },
        ],
        updated_at: Some("2026-11-15T12:00:00Z".to_string()),
        concurrency_token: Some("token_1".to_string()),
        extra: serde_json::Map::new(),
    };

    save_spatial_result(&mut conn, &payload).expect("save");
    assert_eq!(payload.layer_id, "res_trees_01");
    assert_eq!(payload.spatial_results.len(), 2);

    let fetched = get_saved_spatial_result(&mut conn, "res_trees_01").expect("fetch");
    assert_eq!(fetched.layer_name, "Deteksi Pohon Kelapa Sawit");
    assert_eq!(fetched.spatial_results.len(), 2);

    let summaries =
        get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("summaries");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].feature_count, 2);
    assert_eq!(summaries[0].geom_type, "Point");

    let update_req = UpdateSpatialResultPayload {
        id: "res_trees_01".to_string(),
        name: Some("Deteksi Pohon Blok B".to_string()),
        ..Default::default()
    };
    let updated = update_saved_spatial_result(&mut conn, update_req).expect("update");
    assert_eq!(updated.layer_name, "Deteksi Pohon Blok B");

    let deleted = delete_saved_spatial_result(&mut conn, "res_trees_01").expect("delete");
    assert!(deleted);
    assert!(get_saved_spatial_result(&mut conn, "res_trees_01").is_err());
}

#[test]
fn test_update_display_color_overrides_per_feature_simplestyle_only_when_changed() {
    let mut conn = open_in_memory_orm_db();

    let mut props = serde_json::Map::new();
    props.insert("class".to_string(), serde_json::json!("low"));
    props.insert("fill".to_string(), serde_json::json!("#ef4444"));
    props.insert("stroke".to_string(), serde_json::json!("#dc2626"));
    props.insert("fill-opacity".to_string(), serde_json::json!(0.4));

    let payload = LayerPayload {
        layer_id: "cov_m5_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Coverage Zonasi".to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#1a7f37".to_string(),
            opacity: 0.5,
            image_url: None,
            fields: None,
        },
        spatial_results: vec![SpatialResult {
            source: "exec_m5".to_string(),
            geometry: SpatialGeometry::Polygon {
                coordinates: vec![vec![
                    vec![116.85, -1.22],
                    vec![116.86, -1.22],
                    vec![116.86, -1.23],
                    vec![116.85, -1.22],
                ]],
            },
            properties: SpatialProperties::Generic(props),
            image_url: None,
            edited_fields: None,
            extra: serde_json::Map::new(),
        }],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    save_spatial_result(&mut conn, &payload).expect("save");

    // 1. Rename only (without changing display_color): per-class colors must remain intact
    let renamed = update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "cov_m5_01".to_string(),
            name: Some("Coverage Zonasi Baru".to_string()),
            display_color: Some("#1a7f37".to_string()),
            ..Default::default()
        },
    )
    .expect("rename");
    match &renamed.spatial_results[0].properties {
        SpatialProperties::Generic(map) => {
            assert_eq!(map.get("fill").and_then(|v| v.as_str()), Some("#ef4444"));
            assert_eq!(map.get("stroke").and_then(|v| v.as_str()), Some("#dc2626"));
            assert_eq!(map.get("fill-opacity").and_then(|v| v.as_f64()), Some(0.4));
        }
        _ => panic!("expected Generic properties"),
    }

    // 2. Explicitly change display_color: per-feature fill & stroke are cleared, fill-opacity stays intact
    let recolored = update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "cov_m5_01".to_string(),
            display_color: Some("#0074d9".to_string()),
            ..Default::default()
        },
    )
    .expect("recolor");
    match &recolored.spatial_results[0].properties {
        SpatialProperties::Generic(map) => {
            assert!(map.get("fill").is_none());
            assert!(map.get("stroke").is_none());
            assert_eq!(map.get("fill-opacity").and_then(|v| v.as_f64()), Some(0.4));
        }
        _ => panic!("expected Generic properties"),
    }
}

#[test]
fn test_raster_overlay_extra_metrics_and_aoi_roundtrip_via_sqlite() {
    let mut conn = open_in_memory_orm_db();

    let mut extra = serde_json::Map::new();
    extra.insert("aoi_name".to_string(), serde_json::json!("AOI 1"));
    extra.insert(
        "plugin_execution_id".to_string(),
        serde_json::json!("exec_m4"),
    );
    extra.insert(
        "metrics".to_string(),
        serde_json::json!({
            "green_coverage_pct": 64.2,
            "method_used": "ExG",
            "avg_confidence": null
        }),
    );

    let payload = LayerPayload {
        layer_id: "ov_m4_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Vegetation Mask (ExG)".to_string(),
        display_preference: LayerDisplayMode::ImageOverlay {
            image_url: "images/result_image/veg_mask.png".to_string(),
            opacity: 0.75,
            bounds: [[-1.23, 116.84], [-1.22, 116.85]],
            rotation_deg: None,
            fields: None,
        },
        spatial_results: vec![SpatialResult {
            source: "exec_m4".to_string(),
            geometry: SpatialGeometry::Polygon {
                coordinates: vec![vec![
                    vec![116.84, -1.23],
                    vec![116.85, -1.23],
                    vec![116.85, -1.22],
                    vec![116.84, -1.22],
                    vec![116.84, -1.23],
                ]],
            },
            properties: SpatialProperties::Generic(serde_json::Map::new()),
            image_url: None,
            edited_fields: None,
            extra: serde_json::Map::new(),
        }],
        updated_at: None,
        concurrency_token: None,
        extra,
    };

    save_spatial_result(&mut conn, &payload).expect("save overlay");

    let summaries =
        get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("summaries");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].aoi_name.as_deref(), Some("AOI 1"));
    assert_eq!(summaries[0].plugin_execution_id.as_deref(), Some("exec_m4"));
    assert_eq!(summaries[0].metrics_count, 2);
    assert!(!summaries[0].has_manual_edits);

    let fetched = get_saved_spatial_result(&mut conn, "ov_m4_01").expect("fetch overlay");
    assert_eq!(
        fetched.extra.get("aoi_name").and_then(|v| v.as_str()),
        Some("AOI 1")
    );
    assert_eq!(
        fetched
            .extra
            .get("metrics")
            .and_then(|m| m.get("green_coverage_pct"))
            .and_then(|v| v.as_f64()),
        Some(64.2)
    );
}

#[test]
fn test_manual_edits_summary_reflects_custom_fields_and_edited_features() {
    let mut conn = open_in_memory_orm_db();

    let payload = LayerPayload {
        layer_id: "edit_check_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Tree Detections".to_string(),
        display_preference: LayerDisplayMode::Point {
            color: "#16a34a".to_string(),
            icon: "tree".to_string(),
            image_url: None,
            fields: None,
        },
        spatial_results: vec![SpatialResult {
            source: "exec_m7".to_string(),
            geometry: SpatialGeometry::Point {
                coordinates: vec![116.85, -1.22],
            },
            properties: SpatialProperties::Generic(serde_json::Map::new()),
            image_url: None,
            edited_fields: None,
            extra: serde_json::Map::new(),
        }],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    save_spatial_result(&mut conn, &payload).expect("save");
    let before = get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("before");
    assert!(!before[0].has_manual_edits);

    let mut set_map = std::collections::HashMap::new();
    set_map.insert("notes".to_string(), serde_json::json!("Sehat"));

    update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "edit_check_01".to_string(),
            fields: Some(vec![FieldDef {
                key: "notes".to_string(),
                label: "Catatan".to_string(),
                unit: None,
                visible: true,
                custom: true,
                kind: Some("text".to_string()),
            }]),
            feature_edits: Some(vec![FeatureEdit {
                index: 0,
                set: set_map,
                remove: vec![],
            }]),
            ..Default::default()
        },
    )
    .expect("update with manual edits");

    let after = get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("after");
    assert!(after[0].has_manual_edits);
}

#[test]
fn test_delete_photo_action_persists_null_image_url_in_sqlite() {
    let mut conn = open_in_memory_orm_db();

    let payload = LayerPayload {
        layer_id: "photo_del_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Zona Poligon".to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#0ea5e9".to_string(),
            opacity: 0.5,
            image_url: Some("images/result_image/sample.png".to_string()),
            fields: None,
        },
        spatial_results: vec![],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    save_spatial_result(&mut conn, &payload).expect("save");
    let before = get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("before");
    assert_eq!(
        before[0].thumbnail_url.as_deref(),
        Some("images/result_image/sample.png")
    );

    update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "photo_del_01".to_string(),
            image_action: Some("delete".to_string()),
            ..Default::default()
        },
    )
    .expect("delete photo");

    let after = get_saved_spatial_results_summary_scoped(&mut conn, None, false).expect("after");
    assert_eq!(after[0].thumbnail_url, None);

    let fetched = get_saved_spatial_result(&mut conn, "photo_del_01").expect("fetch");
    match fetched.display_preference {
        LayerDisplayMode::Polygon { image_url, .. } => assert_eq!(image_url, None),
        _ => panic!("expected Polygon"),
    }
}

fn seed_project(conn: &mut diesel::sqlite::SqliteConnection, id: &str) {
    diesel::insert_into(project::table)
        .values((
            project::id.eq(id),
            project::name.eq(id),
            project::created_at.eq("2026-12-01T00:00:00Z"),
            project::updated_at.eq("2026-12-01T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed project");
}

fn seed_session(
    conn: &mut diesel::sqlite::SqliteConnection,
    id: &str,
    project_id: &str,
    status: &str,
) {
    diesel::insert_into(session::table)
        .values((
            session::id.eq(id),
            session::project_id.eq(project_id),
            session::name.eq(id),
            session::status.eq(status),
            session::created_at.eq("2026-12-01T00:00:00Z"),
            session::updated_at.eq("2026-12-01T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed session");
}

fn make_scoped_sp(
    id: &str,
    project_id: Option<&str>,
    session_id: Option<&str>,
    name: &str,
) -> LayerPayload {
    LayerPayload {
        layer_id: id.to_string(),
        project_id: project_id.map(ToOwned::to_owned),
        session_id: session_id.map(ToOwned::to_owned),
        layer_name: name.to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#16a34a".to_string(),
            opacity: 0.5,
            image_url: None,
            fields: None,
        },
        spatial_results: vec![],
        updated_at: Some("2026-12-13T10:00:00Z".to_string()),
        concurrency_token: None,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn test_spatial_result_project_isolation_archived_hiding_and_scope_preservation() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_a");
    seed_project(&mut conn, "proj_b");
    seed_project(&mut conn, "proj_c");
    seed_session(&mut conn, "ses_a_active", "proj_a", "active");
    seed_session(&mut conn, "ses_a_archived", "proj_a", "archived");
    seed_session(&mut conn, "ses_b_active", "proj_b", "active");

    save_spatial_result(
        &mut conn,
        &make_scoped_sp(
            "sp_a_active",
            Some("proj_a"),
            Some("ses_a_active"),
            "Hasil Sesi A",
        ),
    )
    .expect("save a_active");
    save_spatial_result(
        &mut conn,
        &make_scoped_sp(
            "sp_a_archived",
            Some("proj_a"),
            Some("ses_a_archived"),
            "Hasil Sesi Arsip",
        ),
    )
    .expect("save a_archived");
    save_spatial_result(
        &mut conn,
        &make_scoped_sp("sp_a_ortho", Some("proj_a"), None, "Hasil Ortho A"),
    )
    .expect("save a_ortho");
    save_spatial_result(
        &mut conn,
        &make_scoped_sp(
            "sp_b_active",
            Some("proj_b"),
            Some("ses_b_active"),
            "Hasil Sesi B",
        ),
    )
    .expect("save b_active");
    save_spatial_result(
        &mut conn,
        &make_scoped_sp("sp_legacy", None, None, "Legacy"),
    )
    .expect("save legacy");

    // 1. Project A only sees sp_a_active & sp_a_ortho (archived, proj_b, and legacy are hidden)
    // Technical reason for `let mut`: in-place `Vec::sort` for deterministic comparison in unit tests.
    let mut a_full_ids: Vec<String> =
        get_saved_spatial_results_scoped(&mut conn, Some("proj_a"), false)
            .expect("scoped full a")
            .into_iter()
            .map(|r| r.layer_id)
            .collect();
    a_full_ids.sort();
    assert_eq!(a_full_ids, vec!["sp_a_active", "sp_a_ortho"]);

    // Technical reason for `let mut`: in-place `Vec::sort` for deterministic comparison in unit tests.
    let mut a_summary_ids: Vec<String> =
        get_saved_spatial_results_summary_scoped(&mut conn, Some("proj_a"), false)
            .expect("scoped summary a")
            .into_iter()
            .map(|s| s.id)
            .collect();
    a_summary_ids.sort();
    assert_eq!(a_summary_ids, vec!["sp_a_active", "sp_a_ortho"]);

    // 2. `layer` table is in sync: get_saved_layers_for_project also isolates spatial_result
    // Technical reason for `let mut`: in-place `Vec::sort` for deterministic comparison in unit tests.
    let mut a_layer_ids: Vec<String> = get_saved_layers_for_project(&mut conn, Some("proj_a"))
        .expect("layers proj_a")
        .into_iter()
        .map(|l| l.layer_id)
        .collect();
    a_layer_ids.sort();
    assert_eq!(a_layer_ids, vec!["sp_a_active", "sp_a_ortho"]);

    // 3. New project (proj_c) is completely empty (0 leaks)
    assert!(
        get_saved_spatial_results_scoped(&mut conn, Some("proj_c"), false)
            .expect("proj_c full")
            .is_empty()
    );
    assert!(
        get_saved_spatial_results_summary_scoped(&mut conn, Some("proj_c"), false)
            .expect("proj_c summary")
            .is_empty()
    );
    assert!(get_saved_layers_for_project(&mut conn, Some("proj_c"))
        .expect("proj_c layers")
        .is_empty());

    // 4. Edit/rename keeps original project_id & session_id intact
    let renamed = update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "sp_a_active".to_string(),
            name: Some("Hasil Sesi A (Edited)".to_string()),
            ..Default::default()
        },
    )
    .expect("rename");
    assert_eq!(renamed.project_id.as_deref(), Some("proj_a"));
    assert_eq!(renamed.session_id.as_deref(), Some("ses_a_active"));
}
