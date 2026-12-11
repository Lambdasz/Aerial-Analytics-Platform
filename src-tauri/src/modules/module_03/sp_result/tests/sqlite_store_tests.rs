//! Pengujian unit Diesel ORM untuk layanan persistensi Spatial Results (`sqlite_store`).

use crate::modules::module_03::db_io::open_in_memory_orm_db;
use crate::modules::module_03::sp_result::sqlite_store::{
    delete_saved_spatial_result, get_saved_spatial_result, get_saved_spatial_results_summary,
    save_spatial_result, update_saved_spatial_result,
};
use crate::modules::module_03::sp_result::types::{
    LayerDisplayMode, LayerPayload, SpatialProperties, SpatialResult, UpdateSpatialResultPayload,
};
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

#[test]
fn test_spatial_result_sqlite_crud() {
    let mut conn = open_in_memory_orm_db();

    let payload = LayerPayload {
        layer_id: "res_trees_01".to_string(),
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

    let summaries = get_saved_spatial_results_summary(&mut conn).expect("summaries");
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

    // 1. Rename saja (tanpa mengubah display_color): warna per-kelas harus tetap utuh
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

    // 2. Ubah display_color secara eksplisit: fill & stroke per-fitur dibersihkan, fill-opacity tetap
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
