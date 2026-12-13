//! Diesel ORM unit tests for the layer configuration persistence service (`layer_storage_io`).

use diesel::prelude::*;

use crate::modules::module_03::layers::layer_state_struct::LayerState;
use crate::modules::module_03::layers::layer_storage_io::{
    delete_saved_layer, get_saved_layers, get_saved_layers_for_project, layer_exists, save_layer,
    save_layers_order, upsert_layer_state,
};
use crate::modules::module_03::orm_schema::{project, session};
use crate::modules::module_03::sp_result::sqlite_store::{
    save_spatial_result, update_saved_spatial_result,
};
use crate::modules::module_03::sp_result::types::{
    LayerDisplayMode, LayerPayload, UpdateSpatialResultPayload,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

fn seed_session(conn: &mut diesel::sqlite::SqliteConnection, id: &str, project_id: &str) {
    diesel::insert_into(session::table)
        .values((
            session::id.eq(id),
            session::project_id.eq(project_id),
            session::name.eq(id),
            session::status.eq("active"),
            session::created_at.eq("2026-12-01T00:00:00Z"),
            session::updated_at.eq("2026-12-01T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed session");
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

#[test]
fn test_layer_sqlite_crud_and_project_isolation() {
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_a");
    seed_project(&mut conn, "proj_b");

    let state_a = LayerState {
        layer_id: "layer_ortho_a".to_string(),
        layer_name: "Balikpapan Ortho A".to_string(),
        category: "raster".to_string(),
        is_visible: true,
        opacity: 0.8,
        z_index: 2,
        source_type: Some("raster".to_string()),
        source_id: Some("ortho_001".to_string()),
        project_id: Some("proj_a".to_string()),
        session_id: None,
    };

    save_layer(&mut conn, &state_a).expect("save layer");

    let all_layers = get_saved_layers(&mut conn).expect("get layers");
    assert_eq!(all_layers.len(), 1);
    assert_eq!(all_layers[0].layer_name, "Balikpapan Ortho A");
    assert_eq!(all_layers[0].project_id.as_deref(), Some("proj_a"));
    assert!(all_layers[0].is_visible);
    assert_eq!(all_layers[0].z_index, 2);
    assert!(layer_exists(&mut conn, "layer_ortho_a").expect("exists"));

    // Scoping by project_id: proj_a gets it, proj_b (new project) & None do not load proj_a's ortho
    let only_a = get_saved_layers_for_project(&mut conn, Some("proj_a")).expect("proj_a layers");
    assert_eq!(only_a.len(), 1);
    assert_eq!(only_a[0].layer_id, "layer_ortho_a");

    let only_b = get_saved_layers_for_project(&mut conn, Some("proj_b")).expect("proj_b layers");
    assert!(only_b.is_empty());

    let no_proj = get_saved_layers_for_project(&mut conn, None).expect("no project layers");
    assert!(no_proj.is_empty());

    let deleted = delete_saved_layer(&mut conn, "layer_ortho_a").expect("delete layer");
    assert!(deleted);
    assert!(get_saved_layers(&mut conn)
        .expect("get layers empty")
        .is_empty());
}

#[test]
fn test_upsert_layer_state_persists_visibility_and_opacity_for_session_aoi_and_annotation() {
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_1");
    seed_session(&mut conn, "ses_1", "proj_1");

    let session_layer = LayerState {
        layer_id: "flight_session:ses_1".to_string(),
        layer_name: "Sesi Pagi".to_string(),
        category: "image_overlay".to_string(),
        is_visible: false,
        opacity: 0.45,
        z_index: 440,
        source_type: Some("session_images".to_string()),
        source_id: Some("ses_1".to_string()),
        project_id: Some("proj_1".to_string()),
        session_id: Some("ses_1".to_string()),
    };
    let aoi_layer = LayerState {
        layer_id: "aoi_polygons".to_string(),
        layer_name: "Area of Interest (AOI)".to_string(),
        category: "aoi".to_string(),
        is_visible: true,
        opacity: 0.35,
        z_index: 439,
        source_type: Some("aoi".to_string()),
        source_id: Some("aoi_polygons".to_string()),
        project_id: None,
        session_id: None,
    };
    let ann_layer = LayerState {
        layer_id: "spatial_annotations".to_string(),
        layer_name: "Spatial Annotations".to_string(),
        category: "annotation".to_string(),
        is_visible: false,
        opacity: 0.9,
        z_index: 438,
        source_type: Some("annotation".to_string()),
        source_id: Some("spatial_annotations".to_string()),
        project_id: None,
        session_id: None,
    };

    upsert_layer_state(&mut conn, session_layer).expect("upsert session");
    upsert_layer_state(&mut conn, aoi_layer).expect("upsert aoi");
    upsert_layer_state(&mut conn, ann_layer).expect("upsert annotation");

    let loaded = get_saved_layers_for_project(&mut conn, Some("proj_1")).expect("load layers");
    assert_eq!(loaded.len(), 3);
    assert_eq!(loaded[0].layer_id, "flight_session:ses_1");
    assert!(!loaded[0].is_visible);
    assert!((loaded[0].opacity - 0.45).abs() < 1e-6);
    assert_eq!(loaded[1].layer_id, "aoi_polygons");
    assert!((loaded[1].opacity - 0.35).abs() < 1e-6);
    assert_eq!(loaded[2].layer_id, "spatial_annotations");
    assert!(!loaded[2].is_visible);
}

#[test]
fn test_save_layers_order_commits_atomically_and_returns_top_first() {
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_1");
    seed_session(&mut conn, "ses_1", "proj_1");

    let ordered = vec![
        LayerState {
            layer_id: "flight_session:ses_1".to_string(),
            layer_name: "Sesi 1".to_string(),
            category: "image_overlay".to_string(),
            is_visible: true,
            opacity: 0.75,
            z_index: 440,
            source_type: Some("session_images".to_string()),
            source_id: Some("ses_1".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_1".to_string()),
        },
        LayerState {
            layer_id: "aoi_polygons".to_string(),
            layer_name: "AOI".to_string(),
            category: "aoi".to_string(),
            is_visible: true,
            opacity: 1.0,
            z_index: 439,
            source_type: Some("aoi".to_string()),
            source_id: Some("aoi_polygons".to_string()),
            project_id: None,
            session_id: None,
        },
        LayerState {
            layer_id: "ortho_1".to_string(),
            layer_name: "Ortho".to_string(),
            category: "raster".to_string(),
            is_visible: true,
            opacity: 1.0,
            z_index: 438,
            source_type: Some("raster".to_string()),
            source_id: Some("ortho_1".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: None,
        },
    ];

    save_layers_order(&mut conn, ordered).expect("save order");
    let loaded = get_saved_layers_for_project(&mut conn, Some("proj_1")).expect("load");
    let ids: Vec<&str> = loaded.iter().map(|l| l.layer_id.as_str()).collect();
    assert_eq!(ids, vec!["flight_session:ses_1", "aoi_polygons", "ortho_1"]);
}

#[test]
fn test_get_saved_layers_filters_out_orphan_deleted_session_layer() {
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_1");
    seed_session(&mut conn, "ses_live", "proj_1");
    seed_session(&mut conn, "ses_deleted", "proj_1");

    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "flight_session:ses_live".to_string(),
            layer_name: "Sesi Live".to_string(),
            category: "image_overlay".to_string(),
            is_visible: true,
            opacity: 0.7,
            z_index: 440,
            source_type: Some("session_images".to_string()),
            source_id: Some("ses_live".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_live".to_string()),
        },
    )
    .expect("upsert live");

    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "flight_session:ses_deleted".to_string(),
            layer_name: "Sesi Dihapus".to_string(),
            category: "image_overlay".to_string(),
            is_visible: true,
            opacity: 0.7,
            z_index: 439,
            source_type: Some("session_images".to_string()),
            source_id: Some("ses_deleted".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_deleted".to_string()),
        },
    )
    .expect("upsert deleted");

    // Simulate permanent deletion of a session in Module 1
    diesel::delete(session::table.filter(session::id.eq("ses_deleted")))
        .execute(&mut conn)
        .expect("delete session");

    let loaded = get_saved_layers_for_project(&mut conn, Some("proj_1")).expect("load");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].layer_id, "flight_session:ses_live");
}

#[test]
fn test_resaving_spatial_result_preserves_user_layer_opacity_and_z_index() {
    let mut conn = open_in_memory_orm_db();

    let payload = LayerPayload {
        layer_id: "sp_keep_prefs".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Kondisi Vegetasi".to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#22c55e".to_string(),
            opacity: 0.6,
            image_url: None,
            fields: None,
        },
        spatial_results: vec![],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    save_spatial_result(&mut conn, &payload).expect("save sp_result");

    // User changes visibility, opacity, and z_index via the Layer List
    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "sp_keep_prefs".to_string(),
            layer_name: "Kondisi Vegetasi".to_string(),
            category: "vector".to_string(),
            is_visible: false,
            opacity: 0.25,
            z_index: 432,
            source_type: Some("spatial_result".to_string()),
            source_id: Some("sp_keep_prefs".to_string()),
            project_id: None,
            session_id: None,
        },
    )
    .expect("upsert user prefs");

    // Renaming the layer via the Edit Modal must not overwrite the user's display preferences
    update_saved_spatial_result(
        &mut conn,
        UpdateSpatialResultPayload {
            id: "sp_keep_prefs".to_string(),
            name: Some("Kondisi Vegetasi Blok B".to_string()),
            ..Default::default()
        },
    )
    .expect("rename sp_result");

    let layers = get_saved_layers(&mut conn).expect("get layers");
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].layer_name, "Kondisi Vegetasi Blok B");
    assert!(!layers[0].is_visible);
    assert!((layers[0].opacity - 0.25).abs() < 1e-6);
    assert_eq!(layers[0].z_index, 432);
}

#[test]
fn test_get_saved_layers_filters_out_orphan_aoi_and_annotation_session_layers() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_1");
    seed_session(&mut conn, "ses_live", "proj_1");
    seed_session(&mut conn, "ses_del", "proj_1");

    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "aoi_session:ses_live".to_string(),
            layer_name: "AOI · Live".to_string(),
            category: "aoi".to_string(),
            is_visible: true,
            opacity: 0.7,
            z_index: 430,
            source_type: Some("aoi".to_string()),
            source_id: Some("ses_live".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_live".to_string()),
        },
    )
    .expect("upsert live aoi");

    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "aoi_session:ses_del".to_string(),
            layer_name: "AOI · Deleted".to_string(),
            category: "aoi".to_string(),
            is_visible: true,
            opacity: 0.5,
            z_index: 431,
            source_type: Some("aoi".to_string()),
            source_id: Some("ses_del".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_del".to_string()),
        },
    )
    .expect("upsert deleted aoi");

    upsert_layer_state(
        &mut conn,
        LayerState {
            layer_id: "annotation_session:ses_del".to_string(),
            layer_name: "Annotations · Deleted".to_string(),
            category: "annotation".to_string(),
            is_visible: false,
            opacity: 0.4,
            z_index: 432,
            source_type: Some("annotation".to_string()),
            source_id: Some("ses_del".to_string()),
            project_id: Some("proj_1".to_string()),
            session_id: Some("ses_del".to_string()),
        },
    )
    .expect("upsert deleted ann");

    diesel::delete(session::table.filter(session::id.eq("ses_del")))
        .execute(&mut conn)
        .expect("delete session");

    let loaded = get_saved_layers_for_project(&mut conn, Some("proj_1")).expect("load layers");
    let ids: Vec<&str> = loaded.iter().map(|l| l.layer_id.as_str()).collect();
    assert_eq!(ids, vec!["aoi_session:ses_live"]);
}
