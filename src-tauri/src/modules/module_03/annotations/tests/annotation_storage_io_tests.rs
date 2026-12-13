//! Diesel ORM unit tests for the annotation persistence service (`annotation_storage_io`).

use diesel::prelude::*;

use crate::modules::module_03::annotations::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::annotations::annotation_storage_io::{
    delete_saved_annotation, get_annotation_by_id, get_saved_annotations_scoped, save_annotation,
    update_annotation,
};
use crate::modules::module_03::orm_schema::{project, session};
use crate::modules::module_03::session_scope_logic::{normalize_scope_query, EntityScopeQuery};
use crate::modules::module_03::tests::open_in_memory_orm_db;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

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

fn make_annotation(
    id: &str,
    project_id: Option<&str>,
    session_id: Option<&str>,
    text: &str,
) -> AnnotationFeature {
    AnnotationFeature {
        id: id.to_string(),
        project_id: project_id.map(ToOwned::to_owned),
        session_id: session_id.map(ToOwned::to_owned),
        schema_version: 1,
        text: text.to_string(),
        geometry: SpatialGeometry::Point {
            coordinates: vec![116.85, -1.22],
        },
        created_at: "2026-11-15T10:00:00Z".to_string(),
        calculated_area_sq_m: None,
        calculated_length_m: None,
    }
}

#[test]
fn test_annotation_sqlite_crud() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    let anno = make_annotation("anno_001", None, None, "Pohon tumbang menutup jalan");

    save_annotation(&mut conn, &anno).expect("save");

    let found = get_annotation_by_id(&mut conn, "anno_001").expect("find");
    assert_eq!(found.text, "Pohon tumbang menutup jalan");

    let updated = AnnotationFeature {
        text: "Pohon sudah dibersihkan".to_string(),
        ..found
    };
    update_annotation(&mut conn, &updated).expect("update");
    let found_updated = get_annotation_by_id(&mut conn, "anno_001").expect("find updated");
    assert_eq!(found_updated.text, "Pohon sudah dibersihkan");

    let list = get_saved_annotations_scoped(&mut conn, &EntityScopeQuery::default()).expect("list");
    assert_eq!(list.len(), 1);

    let deleted = delete_saved_annotation(&mut conn, "anno_001").expect("delete");
    assert!(deleted);
    assert!(get_annotation_by_id(&mut conn, "anno_001").is_err());
}

#[test]
fn test_annotation_scoped_by_project_session_archive_and_preserves_scope_on_update() {
    // Technical reason for `let mut`: Diesel `SqliteConnection` requires a mutable reference to execute queries.
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_a");
    seed_project(&mut conn, "proj_b");
    seed_session(&mut conn, "ses_a1", "proj_a", "active");
    seed_session(&mut conn, "ses_a2", "proj_a", "archived");
    seed_session(&mut conn, "ses_b1", "proj_b", "active");

    save_annotation(
        &mut conn,
        &make_annotation("ann_a1", Some("proj_a"), Some("ses_a1"), "Catatan S1"),
    )
    .expect("save a1");
    save_annotation(
        &mut conn,
        &make_annotation("ann_a2", Some("proj_a"), Some("ses_a2"), "Catatan Arsip"),
    )
    .expect("save a2");
    save_annotation(
        &mut conn,
        &make_annotation("ann_a_proj", Some("proj_a"), None, "Catatan Ortho"),
    )
    .expect("save a_proj");
    save_annotation(
        &mut conn,
        &make_annotation("ann_b1", Some("proj_b"), Some("ses_b1"), "Catatan B"),
    )
    .expect("save b1");
    save_annotation(
        &mut conn,
        &make_annotation("ann_legacy", None, None, "Legacy"),
    )
    .expect("save legacy");

    // 1. Single session proj_a / ses_a1
    let q_single = normalize_scope_query(Some("proj_a"), Some("ses_a1"), false, false);
    let single_ids: Vec<String> = get_saved_annotations_scoped(&mut conn, &q_single)
        .expect("single")
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(single_ids, vec!["ann_a1"]);

    // 2. All active sessions in proj_a (excludes archived ses_a2, excludes proj_b & legacy NULL)
    let q_all = normalize_scope_query(Some("proj_a"), None, false, false);
    // Technical reason for `let mut`: `Vec::sort` sorts in place for deterministic comparison in the unit test.
    let mut all_ids: Vec<String> = get_saved_annotations_scoped(&mut conn, &q_all)
        .expect("all active")
        .into_iter()
        .map(|a| a.id)
        .collect();
    all_ids.sort();
    assert_eq!(all_ids, vec!["ann_a1", "ann_a_proj"]);

    // 3. Project-level only (selection = None)
    let q_proj_only = normalize_scope_query(Some("proj_a"), None, true, false);
    let proj_only_ids: Vec<String> = get_saved_annotations_scoped(&mut conn, &q_proj_only)
        .expect("proj only")
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(proj_only_ids, vec!["ann_a_proj"]);

    // 4. Updating an annotation without passing project_id/session_id preserves its original scope
    update_annotation(
        &mut conn,
        &make_annotation("ann_a1", None, None, "Catatan S1 Diperbarui"),
    )
    .expect("update a1");
    let updated = get_annotation_by_id(&mut conn, "ann_a1").expect("reload a1");
    assert_eq!(updated.text, "Catatan S1 Diperbarui");
    assert_eq!(updated.project_id.as_deref(), Some("proj_a"));
    assert_eq!(updated.session_id.as_deref(), Some("ses_a1"));
}
