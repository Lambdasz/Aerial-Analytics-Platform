//! Seeds rows and baseline schema for tests that exercise a caller-owned SQLite connection.

use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::models::{Image, Project, Session};

use super::flight_session::{naive_to_db, new_project, new_session};

pub(crate) fn init_baseline_schema_for_rusqlite_tests(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(include_str!(
        "../../../migrations/2026-01-01-000000_module_01_baseline/up.sql"
    ))
}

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

pub(crate) fn seed_image(conn: &Connection, image: &Image) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, \
            captured_at, gps_altitude_m, width, height, format, make, camera_model, \
            source_path, content_hash, file_size, raw_sibling_id, analysis_ready, \
            blur_score, is_blurry, heading_deg, exposure_status, focal_length_mm, \
            focal_length_35mm, relative_altitude_m, gsd_m, gsd_source, heading_checked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, 1)",
        params![
            image.id.to_string(),
            image.session_id.to_string(),
            image.file_path,
            image.location_lat,
            image.location_lon,
            image.captured_at.map(naive_to_db),
            image.gps_altitude_m,
            image.width.map(i64::from),
            image.height.map(i64::from),
            image.format,
            image.make,
            image.camera_model,
            image.source_path,
            image.content_hash,
            image.file_size.and_then(|s| i64::try_from(s).ok()),
            image.raw_sibling_id.map(|id| id.to_string()),
            image.analysis_ready.map(i64::from),
            image.blur_score,
            image.is_blurry.map(i64::from),
            image.heading_deg,
            image.exposure_status,
            image.focal_length_mm,
            image.focal_length_35mm.map(i64::from),
            image.relative_altitude_m,
            image.gsd_m,
            image.gsd_source,
        ],
    )?;
    Ok(())
}
