//! Diesel ORM unit tests for the Area of Interest persistence service (`aoi_storage_io`).

use diesel::prelude::*;

use crate::modules::module_03::aoi::aoi_entity_struct::{AoiFeature, AoiGeometry, AoiProperties};
use crate::modules::module_03::aoi::aoi_storage_io::{
    delete_saved_aoi, get_saved_aois_scoped, save_aoi,
};
use crate::modules::module_03::orm_schema::{project, session};
use crate::modules::module_03::session_scope_logic::{normalize_scope_query, EntityScopeQuery};
use crate::modules::module_03::tests::open_in_memory_orm_db;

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

fn make_aoi(
    id: &str,
    project_id: Option<&str>,
    session_id: Option<&str>,
    name: &str,
) -> AoiFeature {
    AoiFeature {
        r#type: "Feature".to_string(),
        properties: AoiProperties {
            aoi_id: id.to_string(),
            project_id: project_id.map(ToOwned::to_owned),
            session_id: session_id.map(ToOwned::to_owned),
            name: name.to_string(),
            aoi_type: Some("Kelapa Sawit".to_string()),
            calculated_area_sq_m: 1000.0,
            perimeter_m: 120.0,
            created_at: "2026-11-15T12:00:00Z".to_string(),
        },
        geometry: AoiGeometry {
            r#type: "Polygon".to_string(),
            coordinates: vec![vec![
                [116.85, -1.22],
                [116.86, -1.22],
                [116.86, -1.23],
                [116.85, -1.22],
            ]],
        },
    }
}

#[test]
fn test_aoi_sqlite_crud() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    let aoi = make_aoi("aoi_test_1", None, None, "Kebun Sawit A");

    save_aoi(&mut conn, &aoi).expect("save aoi");

    let aois = get_saved_aois_scoped(&mut conn, &EntityScopeQuery::default()).expect("get aois");
    assert_eq!(aois.len(), 1);
    assert_eq!(aois[0].properties.name, "Kebun Sawit A");
    assert_eq!(aois[0].geometry.coordinates.len(), 1);

    let deleted = delete_saved_aoi(&mut conn, "aoi_test_1").expect("delete aoi");
    assert!(deleted);

    let aois_after = get_saved_aois_scoped(&mut conn, &EntityScopeQuery::default())
        .expect("get aois after delete");
    assert!(aois_after.is_empty());
}

#[test]
fn test_aoi_scoped_by_project_session_archive_and_preserves_scope_on_edit() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_a");
    seed_project(&mut conn, "proj_b");
    seed_session(&mut conn, "ses_a1", "proj_a", "active");
    seed_session(&mut conn, "ses_a2", "proj_a", "archived");
    seed_session(&mut conn, "ses_b1", "proj_b", "active");

    save_aoi(
        &mut conn,
        &make_aoi("aoi_a1", Some("proj_a"), Some("ses_a1"), "Blok Sesi 1"),
    )
    .expect("save a1");
    save_aoi(
        &mut conn,
        &make_aoi("aoi_a2", Some("proj_a"), Some("ses_a2"), "Blok Arsip"),
    )
    .expect("save a2");
    save_aoi(
        &mut conn,
        &make_aoi("aoi_a_proj", Some("proj_a"), None, "Blok Ortho"),
    )
    .expect("save a_proj");
    save_aoi(
        &mut conn,
        &make_aoi("aoi_b1", Some("proj_b"), Some("ses_b1"), "Blok Proyek B"),
    )
    .expect("save b1");
    save_aoi(&mut conn, &make_aoi("aoi_legacy", None, None, "Legacy")).expect("save legacy");

    // 1. Single session proj_a / ses_a1
    let q_single = normalize_scope_query(Some("proj_a"), Some("ses_a1"), false, false);
    let single_ids: Vec<String> = get_saved_aois_scoped(&mut conn, &q_single)
        .expect("single")
        .into_iter()
        .map(|a| a.properties.aoi_id)
        .collect();
    assert_eq!(single_ids, vec!["aoi_a1"]);

    // 2. All active sessions in proj_a (excludes archived ses_a2, excludes proj_b & legacy NULL)
    let q_all = normalize_scope_query(Some("proj_a"), None, false, false);
    let mut all_ids: Vec<String> = get_saved_aois_scoped(&mut conn, &q_all)
        .expect("all active")
        .into_iter()
        .map(|a| a.properties.aoi_id)
        .collect();
    // Technical reason for `let mut`: `Vec::sort` sorts in place for deterministic comparison in the unit test.
    all_ids.sort();
    assert_eq!(all_ids, vec!["aoi_a1", "aoi_a_proj"]);

    // 3. Project-level only (selection = None)
    let q_proj_only = normalize_scope_query(Some("proj_a"), None, true, false);
    let proj_only_ids: Vec<String> = get_saved_aois_scoped(&mut conn, &q_proj_only)
        .expect("proj only")
        .into_iter()
        .map(|a| a.properties.aoi_id)
        .collect();
    assert_eq!(proj_only_ids, vec!["aoi_a_proj"]);

    // 4. Editing an AOI without resending project_id/session_id preserves its original ownership
    save_aoi(
        &mut conn,
        &make_aoi("aoi_a1", None, None, "Blok Sesi 1 Renamed"),
    )
    .expect("update a1");
    let reloaded = get_saved_aois_scoped(&mut conn, &q_single).expect("reload after edit");
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].properties.name, "Blok Sesi 1 Renamed");
    assert_eq!(reloaded[0].properties.project_id.as_deref(), Some("proj_a"));
    assert_eq!(reloaded[0].properties.session_id.as_deref(), Some("ses_a1"));
}
