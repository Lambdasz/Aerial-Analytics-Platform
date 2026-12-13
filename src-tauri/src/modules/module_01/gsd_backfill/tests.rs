use super::*;
use crate::modules::module_01::flight_session::{image_from_metadata, init_schema, insert_image};
use crate::modules::module_01::test_support::{seed_project, seed_session};
use uuid::Uuid;

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory db");
    init_schema(&conn).expect("init schema");
    conn
}

fn drone_metadata() -> ImageMetadata {
    ImageMetadata {
        width: Some(4000),
        height: Some(3000),
        relative_altitude_m: Some(100.0),
        focal_length_35mm: Some(24),
        focal_length_mm: Some(8.8),
        ..ImageMetadata::default()
    }
}

#[test]
fn update_carries_the_camera_tags_and_estimate() {
    let update = gsd_update(&drone_metadata());
    assert_eq!(update.gsd_source, "focal_35mm");
    assert_eq!(update.focal_length_35mm, Some(24));
    assert!((update.gsd_m.unwrap() - 100.0 * 36.0 / (24.0 * 4000.0)).abs() < 1e-12);
}

#[test]
fn update_without_altitude_is_marked_unavailable() {
    let update = gsd_update(&ImageMetadata::default());
    assert_eq!(update.gsd_m, None);
    assert_eq!(update.gsd_source, GSD_UNAVAILABLE);
}

#[test]
fn import_stores_gsd_and_backfill_only_touches_legacy_rows() {
    let conn = memory_db();
    let project = seed_project(&conn, "p".into(), None).unwrap();
    let session = seed_session(&conn, project.id, None).unwrap();

    let fresh = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/lib/a.jpg".into(),
        &drone_metadata(),
    );
    assert_eq!(fresh.gsd_source.as_deref(), Some("focal_35mm"));
    insert_image(&conn, &fresh).unwrap();

    let mut legacy = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/lib/b.jpg".into(),
        &ImageMetadata::default(),
    );
    legacy.gsd_source = None;
    insert_image(&conn, &legacy).unwrap();

    let pending = pending_rows(&conn).unwrap();
    assert_eq!(
        pending,
        vec![(legacy.id.to_string(), "/lib/b.jpg".to_string())]
    );

    apply_update(
        &conn,
        &legacy.id.to_string(),
        &gsd_update(&drone_metadata()),
    )
    .unwrap();
    assert!(pending_rows(&conn).unwrap().is_empty());
    let stored = crate::modules::module_01::get_image(&conn, legacy.id).unwrap();
    assert_eq!(stored.gsd_source.as_deref(), Some("focal_35mm"));
    assert_eq!(stored.focal_length_35mm, Some(24));
    assert!(stored.gsd_m.is_some());
}

#[test]
fn backfill_leaves_rows_with_missing_files_pending() {
    let conn = memory_db();
    let project = seed_project(&conn, "p".into(), None).unwrap();
    let session = seed_session(&conn, project.id, None).unwrap();
    let mut legacy = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/definitely/missing.jpg".into(),
        &ImageMetadata::default(),
    );
    legacy.gsd_source = None;
    insert_image(&conn, &legacy).unwrap();

    let db = Mutex::new(conn);
    assert_eq!(backfill_gsd(&db), 0);
    assert_eq!(pending_rows(&db.lock().unwrap()).unwrap().len(), 1);
}
