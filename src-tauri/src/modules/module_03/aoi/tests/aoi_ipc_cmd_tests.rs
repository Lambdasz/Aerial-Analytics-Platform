//! Unit tests for the unified `save_aoi` flow (creating new, editing metadata, & editing polygon)
//! in `aoi_ipc_cmd::save_aoi_from_request`.

use diesel::prelude::*;

use crate::modules::module_03::aoi::aoi_entity_struct::Polygon;
use crate::modules::module_03::aoi::aoi_ipc_cmd::save_aoi_from_request;
use crate::modules::module_03::aoi::aoi_ipc_struct::SaveAoiRequest;
use crate::modules::module_03::aoi::aoi_storage_io::get_saved_aois_scoped;
use crate::modules::module_03::orm_schema::{project, session};
use crate::modules::module_03::session_scope_logic::{normalize_scope_query, EntityScopeQuery};
use crate::modules::module_03::tests::open_in_memory_orm_db;

fn seed_project_and_session(conn: &mut diesel::sqlite::SqliteConnection) {
    diesel::insert_into(project::table)
        .values((
            project::id.eq("proj_1"),
            project::name.eq("Proyek Sawit"),
            project::created_at.eq("2026-12-01T00:00:00Z"),
            project::updated_at.eq("2026-12-01T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed project");
    diesel::insert_into(session::table)
        .values((
            session::id.eq("sess_1"),
            session::project_id.eq("proj_1"),
            session::name.eq("Sesi 1"),
            session::status.eq("active"),
            session::created_at.eq("2026-12-01T00:00:00Z"),
            session::updated_at.eq("2026-12-01T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed session");
}

fn small_square() -> Polygon {
    vec![vec![
        [116.833, -1.270],
        [116.834, -1.270],
        [116.834, -1.271],
        [116.833, -1.271],
        [116.833, -1.270],
    ]]
}

fn larger_square() -> Polygon {
    vec![vec![
        [116.833, -1.270],
        [116.835, -1.270],
        [116.835, -1.272],
        [116.833, -1.272],
        [116.833, -1.270],
    ]]
}

#[test]
fn test_save_aoi_request_creates_new_aoi_with_metrics_and_default_timestamp() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project_and_session(&mut conn);

    let created = save_aoi_from_request(
        &mut conn,
        SaveAoiRequest {
            aoi_id: "aoi_unified_1".into(),
            project_id: Some("proj_1".into()),
            session_id: Some("sess_1".into()),
            name: "Blok Baru".into(),
            aoi_type: Some("Analisis".into()),
            polygon: small_square(),
            created_at: None,
        },
    )
    .expect("create via save_aoi_from_request");

    assert_eq!(created.properties.aoi_id, "aoi_unified_1");
    assert_eq!(created.properties.name, "Blok Baru");
    assert!(!created.properties.created_at.is_empty());
    assert!(created.properties.calculated_area_sq_m > 10_000.0);
    assert!(created.properties.perimeter_m > 400.0);

    let query = normalize_scope_query(Some("proj_1"), Some("sess_1"), false, false);
    let stored = get_saved_aois_scoped(&mut conn, &query).expect("load stored aoi");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].properties.aoi_id, "aoi_unified_1");
}

#[test]
fn test_save_aoi_request_updates_metadata_and_polygon_without_duplicating_rows() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project_and_session(&mut conn);

    let initial = save_aoi_from_request(
        &mut conn,
        SaveAoiRequest {
            aoi_id: "aoi_edit_1".into(),
            project_id: Some("proj_1".into()),
            session_id: Some("sess_1".into()),
            name: "Blok Awal".into(),
            aoi_type: Some("Sawit".into()),
            polygon: small_square(),
            created_at: Some("2026-12-01T00:00:00Z".into()),
        },
    )
    .expect("initial create");

    // 1. Metadata-only edit (without changing the polygon or resending scope)
    let _ = save_aoi_from_request(
        &mut conn,
        SaveAoiRequest {
            aoi_id: "aoi_edit_1".into(),
            project_id: None,
            session_id: None,
            name: "Blok Rename".into(),
            aoi_type: Some("Konservasi".into()),
            polygon: small_square(),
            created_at: Some("2026-12-01T00:00:00Z".into()),
        },
    )
    .expect("metadata edit");

    let query = normalize_scope_query(Some("proj_1"), Some("sess_1"), false, false);
    let after_meta = get_saved_aois_scoped(&mut conn, &query).expect("reload after meta edit");
    assert_eq!(after_meta.len(), 1);
    assert_eq!(after_meta[0].properties.name, "Blok Rename");
    assert_eq!(
        after_meta[0].properties.aoi_type.as_deref(),
        Some("Konservasi")
    );
    assert_eq!(
        after_meta[0].properties.project_id.as_deref(),
        Some("proj_1")
    );
    assert_eq!(
        after_meta[0].properties.session_id.as_deref(),
        Some("sess_1")
    );

    // 2. Resize polygon to a larger area (area & perimeter must be recomputed, still 1 row)
    let resized = save_aoi_from_request(
        &mut conn,
        SaveAoiRequest {
            aoi_id: "aoi_edit_1".into(),
            project_id: Some("proj_1".into()),
            session_id: Some("sess_1".into()),
            name: "Blok Diperluas".into(),
            aoi_type: Some("Konservasi".into()),
            polygon: larger_square(),
            created_at: Some("2026-12-01T00:00:00Z".into()),
        },
    )
    .expect("polygon edit");

    assert!(
        resized.properties.calculated_area_sq_m > initial.properties.calculated_area_sq_m * 3.5
    );
    assert!(resized.properties.perimeter_m > initial.properties.perimeter_m * 1.8);

    let after_resize = get_saved_aois_scoped(&mut conn, &query).expect("reload after resize");
    assert_eq!(after_resize.len(), 1);
    assert_eq!(after_resize[0].properties.name, "Blok Diperluas");
    assert_eq!(after_resize[0].geometry.coordinates, larger_square());
}

#[test]
fn test_save_aoi_request_rejects_invalid_polygon_without_persisting() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();

    let err = save_aoi_from_request(
        &mut conn,
        SaveAoiRequest {
            aoi_id: "aoi_invalid".into(),
            project_id: None,
            session_id: None,
            name: "Tidak Valid".into(),
            aoi_type: None,
            polygon: vec![vec![[116.833, -1.270], [116.834, -1.270]]],
            created_at: None,
        },
    );
    assert!(err.is_err());

    let stored = get_saved_aois_scoped(&mut conn, &EntityScopeQuery::default()).expect("list");
    assert!(stored.is_empty());
}
