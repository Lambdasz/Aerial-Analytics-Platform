use rusqlite::{params, Connection};

use super::*;
use crate::models::ImageMetadata;
use crate::modules::module_01::flight_session;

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
    let dated = flight_session::create_session(&raw, project.id, Some("Dated".into())).unwrap();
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
    flight_session::recalculate_session_date_range(&raw, dated.id).unwrap();
    let listed = store.get_sessions_by_project(project.id).unwrap();
    assert_same_ipc_value(
        &listed,
        flight_session::get_sessions_by_project(&raw, project.id).unwrap(),
    );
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
    let project = flight_session::create_project(&raw, "Legacy".into(), None).unwrap();
    let session =
        flight_session::create_session(&raw, project.id, Some("Old session".into())).unwrap();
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
    let uri = format!("file:test-{}?mode=memory&cache=shared", Uuid::new_v4());
    let raw = Connection::open(&uri).unwrap();
    flight_session::init_schema(&raw).unwrap();
    let store = SessionStore::new(PathBuf::from(uri));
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
    let project = flight_session::create_project(&raw, "Survey".into(), None).unwrap();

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
