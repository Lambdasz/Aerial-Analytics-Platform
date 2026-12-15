use super::*;
use crate::modules::module_01::flight_session::image_from_metadata;
use uuid::Uuid;

struct TestDb {
    _dir: tempfile::TempDir,
    store: SessionStore,
}

fn test_db() -> TestDb {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("gsd_backfill.db");
    let store = SessionStore::new(path);
    store.run_migrations().expect("migrations");
    TestDb { _dir: dir, store }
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
    let env = test_db();
    let project = env.store.create_project("p".into(), None).unwrap();
    let session = env.store.create_session(project.id, None).unwrap();

    let fresh = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/lib/a.jpg".into(),
        &drone_metadata(),
    );
    assert_eq!(fresh.gsd_source.as_deref(), Some("focal_35mm"));
    env.store.insert_image(&fresh).unwrap();

    let legacy = crate::models::Image {
        gsd_source: None,
        ..image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/lib/b.jpg".into(),
            &ImageMetadata::default(),
        )
    };
    env.store.insert_image(&legacy).unwrap();

    let pending = env.store.pending_gsd_rows().unwrap();
    assert_eq!(
        pending,
        vec![(legacy.id.to_string(), "/lib/b.jpg".to_string())]
    );

    env.store
        .apply_gsd_update(&legacy.id.to_string(), &gsd_update(&drone_metadata()))
        .unwrap();
    assert!(env.store.pending_gsd_rows().unwrap().is_empty());
    let stored = env.store.get_image(legacy.id).unwrap();
    assert_eq!(stored.gsd_source.as_deref(), Some("focal_35mm"));
    assert_eq!(stored.focal_length_35mm, Some(24));
    assert!(stored.gsd_m.is_some());
}

#[test]
fn backfill_leaves_rows_with_missing_files_pending() {
    let env = test_db();
    let project = env.store.create_project("p".into(), None).unwrap();
    let session = env.store.create_session(project.id, None).unwrap();
    let legacy = crate::models::Image {
        gsd_source: None,
        ..image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/definitely/missing.jpg".into(),
            &ImageMetadata::default(),
        )
    };
    env.store.insert_image(&legacy).unwrap();

    assert_eq!(backfill_gsd(&env.store), 0);
    assert_eq!(env.store.pending_gsd_rows().unwrap().len(), 1);
}
