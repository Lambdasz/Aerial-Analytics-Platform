//! Seeds rows for tests that exercise a caller-owned SQLite connection.

use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::models::{Project, Session};

use super::flight_session::{new_project, new_session};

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
