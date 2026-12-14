use rusqlite::{params, Connection};

use super::*;
use crate::models::ImageMetadata;
use crate::modules::module_01::flight_session;
use crate::modules::module_01::test_support::{seed_project, seed_session};

fn assert_same_ipc_value(actual: impl serde::Serialize, expected: impl serde::Serialize) {
    assert_eq!(
        serde_json::to_value(actual).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn routine_operations_share_projects_sessions_and_images_with_rusqlite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aerial.db");
    let raw = Connection::open(&path).unwrap();
    flight_session::init_schema(&raw).unwrap();
    let store = SessionStore::new(path);

    let project = store
        .create_project("Survey".into(), Some("North".into()))
        .unwrap();
    assert_same_ipc_value(
        flight_session::get_project(&raw, project.id).unwrap(),
        &project,
    );
    let updated = store
        .update_project(project.id, "Field survey".into(), None)
        .unwrap();
    assert_same_ipc_value(store.get_project(project.id).unwrap(), &updated);
    assert_same_ipc_value(store.list_projects().unwrap(), [&updated]);

    let undated = store.create_session(project.id, None).unwrap();
    assert!(undated.date_start.is_none() && undated.date_end.is_none());
    assert_same_ipc_value(
        flight_session::get_session(&raw, undated.id).unwrap(),
        &undated,
    );
    let dated = seed_session(&raw, project.id, Some("Dated".into())).unwrap();
    let metadata = ImageMetadata {
        date_time_original: Some("2026-08-17T11:30:00".parse().unwrap()),
        ..Default::default()
    };
    let image = flight_session::image_from_metadata(
        Uuid::new_v4(),
        dated.id,
        "/library/first.jpg".into(),
        &metadata,
    );
    flight_session::insert_image(&raw, &image).unwrap();
    store.recalculate_session_date_range(dated.id).unwrap();
    let listed = store.get_sessions_by_project(project.id).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, dated.id);
    assert_eq!(listed[1].id, undated.id);
    assert_eq!(
        store.get_images_by_session(dated.id).unwrap().as_slice(),
        std::slice::from_ref(&image)
    );
    assert_eq!(store.count_images_by_project(project.id).unwrap(), 1);
    raw.execute(
        "UPDATE image SET width = 'malformed' WHERE id = ?1",
        [image.id.to_string()],
    )
    .unwrap();
    assert_eq!(
        store.get_images_by_session(dated.id).unwrap_err().code(),
        "DB_ERROR"
    );

    store
        .update_session_name(undated.id, "Renamed".into())
        .unwrap();
    let archived = store
        .update_session_status(undated.id, SessionStatus::Archived)
        .unwrap();
    assert_eq!(archived.name, "Renamed");
    assert_same_ipc_value(store.get_session(undated.id).unwrap(), &archived);
    assert_same_ipc_value(
        flight_session::get_session(&raw, undated.id).unwrap(),
        archived,
    );
    let absent = Uuid::new_v4();
    assert!(
        matches!(store.update_session_name(absent, "Missing".into()), Err(SessionError::NotFound { session_id }) if session_id == absent)
    );
    assert!(
        matches!(store.create_session(absent, None), Err(SessionError::ProjectNotFound { project_id }) if project_id == absent)
    );
}

#[test]
fn orm_reads_migrated_rows_and_rejects_an_invalid_stored_status() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    let raw = Connection::open(&path).unwrap();
    flight_session::init_schema(&raw).unwrap();
    let project = seed_project(&raw, "Legacy".into(), None).unwrap();
    let session = seed_session(&raw, project.id, Some("Old session".into())).unwrap();
    raw.execute_batch(
        "DROP TABLE image; CREATE TABLE image (
        id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL,
        file_path TEXT NOT NULL UNIQUE,
        location_lat REAL NOT NULL,
        location_lon REAL NOT NULL,
        captured_at TEXT NOT NULL
    ); DELETE FROM schema_migration WHERE name = 'session_capture_date_range_v1';",
    )
    .unwrap();
    raw.execute("INSERT INTO image VALUES (?1, ?2, '/library/legacy.jpg', -7.0, 110.0, '2026-08-17 11:30:00')", params![Uuid::new_v4().to_string(), session.id.to_string()]).unwrap();
    flight_session::init_schema(&raw).unwrap();

    let store = SessionStore::new(path);
    let row = store.get_session(session.id).unwrap();
    assert_eq!(row.date_start, Some("2026-08-17T11:30:00".parse().unwrap()));
    assert_eq!(
        store.get_images_by_session(session.id).unwrap(),
        flight_session::get_images_by_session(&raw, session.id).unwrap()
    );

    raw.execute_batch("PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    raw.execute(
        "UPDATE session SET status = 'obsolete' WHERE id = ?1",
        [session.id.to_string()],
    )
    .unwrap();
    assert_eq!(
        store.get_session(session.id).unwrap_err().code(),
        "DB_ERROR"
    );
}

#[test]
fn both_drivers_can_read_the_named_in_memory_database() {
    let (raw, store) = memory_store();
    let project = store.create_project("Temporary".into(), None).unwrap();
    assert_same_ipc_value(
        flight_session::get_project(&raw, project.id).unwrap(),
        &project,
    );
}

#[cfg(unix)]
#[test]
fn both_drivers_read_each_others_writes_at_a_non_utf8_path() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join(OsStr::from_bytes(b"survey-\xff?mode=ro#%2f.db"));
    let raw = Connection::open(&path).unwrap();
    flight_session::init_schema(&raw).unwrap();
    let project = seed_project(&raw, "Survey".into(), None).unwrap();

    let store = SessionStore::new(path);
    assert_same_ipc_value(store.get_project(project.id).unwrap(), &project);

    let renamed = store
        .update_project(project.id, "Resurvey".into(), None)
        .unwrap();
    assert_eq!(renamed.name, "Resurvey");
    assert_same_ipc_value(
        flight_session::get_project(&raw, project.id).unwrap(),
        renamed,
    );
}

/// Creates a shared SQLite database for tests that exercise both drivers.
fn memory_store() -> (Connection, SessionStore) {
    let uri = format!("file:test-{}?mode=memory&cache=shared", Uuid::new_v4());
    let raw = Connection::open(&uri).unwrap();
    flight_session::init_schema(&raw).unwrap();
    (raw, SessionStore::new(PathBuf::from(uri)))
}

#[test]
fn session_create_get_round_trip() {
    let (_raw, store) = memory_store();
    let project = store.create_project("Survey".into(), None).unwrap();
    let created = store
        .create_session(project.id, Some("Trip".into()))
        .unwrap();
    let fetched = store.get_session(created.id).unwrap();
    assert_eq!(fetched.name, "Trip");
    assert_eq!(fetched.date_start, None);
    assert_eq!(fetched.date_end, None);
    assert_same_ipc_value(fetched, created);
}

#[test]
fn project_crud_round_trip() {
    let (_raw, store) = memory_store();
    let created = store
        .create_project("Survey Alpha".into(), Some("Desc".into()))
        .unwrap();
    assert_same_ipc_value(store.get_project(created.id).unwrap(), &created);
    assert_same_ipc_value(store.list_projects().unwrap(), [&created]);

    let updated = store
        .update_project(created.id, "Survey Beta".into(), Some("New Desc".into()))
        .unwrap();
    assert_eq!(updated.name, "Survey Beta");
    assert_eq!(updated.description.as_deref(), Some("New Desc"));

    store.delete_project(created.id).unwrap();
    assert!(
        matches!(store.get_project(created.id), Err(SessionError::ProjectNotFound { project_id }) if project_id == created.id)
    );
}

#[test]
fn project_not_found_on_get_or_update() {
    let (_raw, store) = memory_store();
    let missing = Uuid::new_v4();
    assert!(
        matches!(store.get_project(missing), Err(SessionError::ProjectNotFound { project_id }) if project_id == missing)
    );
    assert!(
        matches!(store.update_project(missing, "Name".into(), None), Err(SessionError::ProjectNotFound { project_id }) if project_id == missing)
    );
}

#[test]
fn create_session_rejects_missing_project() {
    let (_raw, store) = memory_store();
    let missing = Uuid::new_v4();
    assert!(
        matches!(store.create_session(missing, None), Err(SessionError::ProjectNotFound { project_id }) if project_id == missing)
    );
}

#[test]
fn count_images_by_project_aggregates_across_sessions() {
    let (raw, store) = memory_store();
    let first = store.create_project("First survey".into(), None).unwrap();
    let second = store.create_project("Second survey".into(), None).unwrap();
    let first_session = store.create_session(first.id, None).unwrap();
    let second_session = store.create_session(first.id, None).unwrap();
    let third_session = store.create_session(second.id, None).unwrap();

    for (session_id, path) in [
        (first_session.id, "/1.jpg"),
        (first_session.id, "/2.jpg"),
        (second_session.id, "/3.jpg"),
        (third_session.id, "/4.jpg"),
    ] {
        let image = flight_session::image_from_metadata(
            Uuid::new_v4(),
            session_id,
            path.into(),
            &ImageMetadata::default(),
        );
        flight_session::insert_image(&raw, &image).unwrap();
    }

    assert_eq!(store.count_images_by_project(first.id).unwrap(), 3);
    assert_eq!(store.count_images_by_project(second.id).unwrap(), 1);
}

#[test]
fn orm_reads_projects_and_sessions_from_utf16_databases() {
    for encoding in ["UTF-16le", "UTF-16be"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("utf16.db");
        let raw = Connection::open(&path).unwrap();
        raw.pragma_update(None, "encoding", encoding).unwrap();
        flight_session::init_schema(&raw).unwrap();
        let project = seed_project(&raw, "Lahan Śurvéy".into(), Some("Utara 🌿".into())).unwrap();
        let session = seed_session(&raw, project.id, Some("Penerbangan 你好".into())).unwrap();
        let store = SessionStore::new(path);

        assert_same_ipc_value(store.get_project(project.id).unwrap(), &project);
        assert_same_ipc_value(store.get_session(session.id).unwrap(), &session);
        let renamed = store
            .update_session_name(session.id, "Penerbangan kedua 🌿".into())
            .unwrap();
        assert_same_ipc_value(
            flight_session::get_session(&raw, session.id).unwrap(),
            renamed,
        );
    }
}

#[test]
fn app_database_shares_private_in_memory_overrides_between_drivers() {
    let dir = tempfile::tempdir().unwrap();
    let unused_file = dir.path().join("private.db");
    let absolute_uri = format!("file:{}?mode=memory&cache=private", unused_file.display());
    for input in [
        ":memory:",
        "file::memory:?cache=private",
        "file:aap-review?mode=memory&cache=private",
        "file:aap-review?mode=mem%6Fry",
        &absolute_uri,
    ] {
        let (path, raw) = crate::open_app_database(PathBuf::from(input)).unwrap();
        flight_session::init_schema(&raw).unwrap();
        let project = seed_project(&raw, "Temporary survey".into(), None).unwrap();
        let store = SessionStore::new(path);

        assert_same_ipc_value(store.get_project(project.id).unwrap(), &project);
        let session = store.create_session(project.id, None).unwrap();
        assert_same_ipc_value(
            flight_session::get_session(&raw, session.id).unwrap(),
            session,
        );
    }
    assert!(!unused_file.exists());
}

#[test]
fn duplicate_matches_are_scoped_to_the_project_across_batches() {
    let (raw, store) = memory_store();
    let project = store.create_project("Survey".into(), None).unwrap();
    let other_project = store.create_project("Other survey".into(), None).unwrap();
    let first = store.create_session(project.id, Some("A".into())).unwrap();
    let second = store.create_session(project.id, Some("B".into())).unwrap();
    let other = store.create_session(other_project.id, None).unwrap();

    let first_id = Uuid::from_u128(1);
    let second_id = Uuid::from_u128(2_001);
    let other_id = Uuid::from_u128(2_002);
    for (id, session_id, path) in [
        (first_id, first.id, "/library/original.jpg"),
        (second_id, second.id, "/library/retained.jpg"),
        (other_id, other.id, "/library/unrelated.jpg"),
    ] {
        let image = flight_session::image_from_metadata(
            id,
            session_id,
            path.into(),
            &ImageMetadata::default(),
        );
        flight_session::insert_image(&raw, &image).unwrap();
    }

    assert!(store
        .get_duplicate_matches(project.id, vec![])
        .unwrap()
        .is_empty());
    let mut ids: Vec<_> = (1..=2_002).map(Uuid::from_u128).collect();
    ids.push(first_id);
    let mut matches = store.get_duplicate_matches(project.id, ids).unwrap();
    matches.sort_by(|left, right| left.image_id.cmp(&right.image_id));
    assert_eq!(
        matches,
        [
            DuplicateMatch {
                image_id: first_id.to_string(),
                file_name: "original.jpg".into(),
                session_id: first.id.to_string(),
                session_name: "A".into(),
            },
            DuplicateMatch {
                image_id: second_id.to_string(),
                file_name: "retained.jpg".into(),
                session_id: second.id.to_string(),
                session_name: "B".into(),
            },
        ]
    );
    assert_eq!(
        serde_json::to_value(&matches[0]).unwrap(),
        serde_json::json!({
            "imageId": first_id.to_string(),
            "fileName": "original.jpg",
            "sessionId": first.id.to_string(),
            "sessionName": "A"
        })
    );
}

#[test]
fn project_image_stats_count_rows_and_average_non_null_scores() {
    let (raw, store) = memory_store();
    let mut project_assertions = Vec::new();
    for (name, scores_by_session, expected) in [
        (
            "Mixed",
            vec![vec![Some(0.0), Some(20.0)], vec![Some(40.0), None]],
            (4, Some(20.0)),
        ),
        ("Other", vec![vec![Some(900.0)]], (1, Some(900.0))),
        ("Empty", vec![vec![]], (0, None)),
        ("Unscored", vec![vec![None, None]], (2, None)),
        ("Zero", vec![vec![Some(0.0)]], (1, Some(0.0))),
    ] {
        let project = store.create_project(name.into(), None).unwrap();
        for (index, scores) in scores_by_session.into_iter().enumerate() {
            let session = store.create_session(project.id, None).unwrap();
            for (image_index, score) in scores.into_iter().enumerate() {
                let mut image = flight_session::image_from_metadata(
                    Uuid::new_v4(),
                    session.id,
                    format!("/{name}-{index}-{image_index}.jpg"),
                    &ImageMetadata::default(),
                );
                image.blur_score = score;
                flight_session::insert_image(&raw, &image).unwrap();
            }
            if index == 1 || name == "Empty" {
                store
                    .update_session_status(session.id, SessionStatus::Archived)
                    .unwrap();
            }
        }
        // Assert after the other project has been seeded as well.
        project_assertions.push((project.id, expected));
    }
    for (id, (count, average)) in project_assertions {
        assert_same_ipc_value(
            store.get_project_image_stats(id).unwrap(),
            serde_json::json!({"imageCount": count, "averageSharpness": average}),
        );
        assert_eq!(store.count_images_by_project(id).unwrap(), count);
    }
}

#[test]
fn sweep_reads_list_every_row_and_fail_on_one_that_is_not_text() {
    let (raw, store) = memory_store();
    let project = seed_project(&raw, "Survey".into(), None).unwrap();
    let session = seed_session(&raw, project.id, None).unwrap();
    assert_eq!(
        store.known_session_scopes().unwrap(),
        HashSet::from([(project.id.to_string(), session.id.to_string())])
    );
    let image = flight_session::image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/library/a.jpg".into(),
        &ImageMetadata::default(),
    );
    flight_session::insert_image(&raw, &image).unwrap();
    assert_eq!(store.all_image_paths().unwrap(), ["/library/a.jpg"]);

    // Skipping the row instead would make the sweep trash a file still in use.
    raw.execute("UPDATE image SET file_path = x'00ff'", [])
        .unwrap();
    assert_eq!(store.all_image_paths().unwrap_err().code(), "DB_ERROR");
}

#[test]
fn single_image_reads_match_the_rusqlite_versions() {
    let (raw, store) = memory_store();
    let project = seed_project(&raw, "Survey".into(), None).unwrap();
    let session = seed_session(&raw, project.id, None).unwrap();
    let image = flight_session::image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/library/a.jpg".into(),
        &ImageMetadata::default(),
    );
    flight_session::insert_image(&raw, &image).unwrap();

    assert_eq!(
        store.get_image(image.id).unwrap(),
        flight_session::get_image(&raw, image.id).unwrap()
    );
    assert_eq!(
        store.find_image_by_path("/library/a.jpg").unwrap(),
        flight_session::find_image_by_path(&raw, "/library/a.jpg").unwrap()
    );

    let absent = Uuid::new_v4();
    assert!(
        matches!(store.get_image(absent), Err(SessionError::ImageNotFound { image_id }) if image_id == absent)
    );
    assert_eq!(store.find_image_by_path("/library/none.jpg").unwrap(), None);
}

/// A project with one image in each of two sessions.
fn two_sessions_with_images(raw: &Connection) -> (Project, [Session; 2], [Image; 2]) {
    let project = seed_project(raw, "Survey".into(), None).unwrap();
    let sessions = [(); 2].map(|()| seed_session(raw, project.id, None).unwrap());
    let images = [0, 1].map(|index| {
        let image = flight_session::image_from_metadata(
            Uuid::new_v4(),
            sessions[index].id,
            format!("/library/{}-{index}.jpg", project.id),
            &ImageMetadata::default(),
        );
        flight_session::insert_image(raw, &image).unwrap();
        image
    });
    (project, sessions, images)
}

#[test]
fn delete_session_removes_only_that_session_and_its_images() {
    let (raw, store) = memory_store();
    let (_project, [gone, kept], [gone_image, kept_image]) = two_sessions_with_images(&raw);

    store.delete_session(gone.id).unwrap();

    assert!(matches!(
        store.get_session(gone.id),
        Err(SessionError::NotFound { .. })
    ));
    assert!(matches!(
        store.get_image(gone_image.id),
        Err(SessionError::ImageNotFound { .. })
    ));
    assert_eq!(store.get_images_by_session(kept.id).unwrap(), [kept_image]);
    assert!(
        matches!(store.delete_session(gone.id), Err(SessionError::NotFound { session_id }) if session_id == gone.id)
    );
    assert_eq!(store.all_image_paths().unwrap().len(), 1);
}

#[test]
fn delete_project_cascades_and_leaves_other_projects_alone() {
    let (raw, store) = memory_store();
    let (gone, _, _) = two_sessions_with_images(&raw);
    let (kept, kept_sessions, _) = two_sessions_with_images(&raw);

    store.delete_project(gone.id).unwrap();

    assert!(matches!(
        store.get_project(gone.id),
        Err(SessionError::ProjectNotFound { .. })
    ));
    assert_eq!(store.known_session_scopes().unwrap().len(), 2);
    assert_eq!(store.count_images_by_project(kept.id).unwrap(), 2);
    assert!(store.get_session(kept_sessions[0].id).is_ok());
    assert_eq!(store.all_image_paths().unwrap().len(), 2);

    let absent = Uuid::new_v4();
    assert!(
        matches!(store.delete_project(absent), Err(SessionError::ProjectNotFound { project_id }) if project_id == absent)
    );
}

#[test]
fn delete_session_that_fails_part_way_keeps_its_images() {
    let (raw, store) = memory_store();
    let (_project, [session, _], [image, _]) = two_sessions_with_images(&raw);
    raw.execute_batch(
        "CREATE TRIGGER keep_session BEFORE DELETE ON session
         BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    )
    .unwrap();

    assert!(store.delete_session(session.id).is_err());

    assert_eq!(store.get_images_by_session(session.id).unwrap(), [image]);
}
