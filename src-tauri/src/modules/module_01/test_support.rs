//! Test databases and seed rows, plus helpers that run a `SessionStore`
//! write against the database behind a test's own connection.

use std::cell::RefCell;
use std::path::PathBuf;

use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::models::image::ContentHash;
use crate::models::{Project, Session};

use super::blur_detection::SessionBlurStats;
use super::error::SessionError;
use super::flight_session::{new_project, new_session};
use super::orm::SessionStore;

pub(crate) fn seed_project(
    conn: &Connection,
    name: String,
    description: Option<String>,
) -> rusqlite::Result<Project> {
    let project = new_project(name, description);
    conn.execute(
        "INSERT INTO project (id, name, description, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![
            project.id.to_string(),
            project.name,
            project.description,
            project.created_at.to_rfc3339(),
        ],
    )?;
    Ok(project)
}

pub(crate) fn seed_session(
    conn: &Connection,
    project_id: Uuid,
    name: Option<String>,
) -> rusqlite::Result<Session> {
    let session = new_session(project_id, name);
    conn.execute(
        "INSERT INTO session (id, project_id, name, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![
            session.id.to_string(),
            project_id.to_string(),
            session.name,
            session.created_at.to_rfc3339(),
        ],
    )?;
    Ok(session)
}

/// An empty database in a temporary file. A plain `:memory:` database would be
/// invisible to the store, which opens its own connection. The folder lives as
/// long as the test's thread.
pub(crate) fn file_db() -> Connection {
    thread_local! {
        static DIRS: RefCell<Vec<tempfile::TempDir>> = const { RefCell::new(Vec::new()) };
    }
    let dir = tempfile::tempdir().expect("database folder");
    let conn = Connection::open(dir.path().join("aerial.db")).expect("database");
    DIRS.with(|dirs| dirs.borrow_mut().push(dir));
    conn
}

pub(crate) fn store_for(conn: &Connection) -> SessionStore {
    let path = conn.path().filter(|path| !path.is_empty());
    SessionStore::new(PathBuf::from(path.expect("a file-backed test database")))
}

pub(crate) fn assign_image_to_session(
    conn: &Connection,
    session_id: Uuid,
    image_id: Uuid,
) -> Result<(), SessionError> {
    store_for(conn).assign_image_to_session(session_id, image_id)
}

pub(crate) fn recalculate_session_date_range(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    store_for(conn).recalculate_session_date_range(session_id)
}

pub(crate) fn known_hashes_for_project(
    conn: &Connection,
    project_id: Uuid,
) -> Result<Vec<(String, ContentHash)>, SessionError> {
    store_for(conn).known_hashes_for_project(project_id)
}

pub(crate) fn delete_image_row(conn: &Connection, image_id: Uuid) -> Result<(), SessionError> {
    store_for(conn).delete_image_row(image_id)
}

pub(crate) fn move_image_row(
    conn: &Connection,
    image_id: Uuid,
    target_session_id: Uuid,
    new_file_path: &str,
) -> Result<(), SessionError> {
    store_for(conn).move_image_row(image_id, target_session_id, new_file_path)
}

pub(crate) fn link_sibling(
    conn: &Connection,
    sibling_id: Uuid,
    image_id: Uuid,
) -> Result<(), SessionError> {
    store_for(conn).link_sibling(sibling_id, image_id)
}

pub(crate) fn reclassify_session_blur(
    conn: &Connection,
    session_id: Uuid,
    classify: impl Fn(f64, &SessionBlurStats) -> bool,
) -> Result<(), SessionError> {
    store_for(conn).reclassify_session_blur(session_id, classify)
}

pub(crate) fn finalize_session(conn: &Connection, session_id: Uuid) -> Result<(), SessionError> {
    store_for(conn).finalize_session(session_id)
}

pub(crate) fn copy_paired_dng_scores(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    store_for(conn).copy_paired_dng_scores(session_id)
}
