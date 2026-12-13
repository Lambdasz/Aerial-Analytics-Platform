//! Diesel ORM SQLite persistence service for drone photo entities,
//! reading directly from Module 1's canonical source (`image` JOIN `session`).

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::drone_photo_orm_struct::{Module1ImageCountRow, Module1ImageRow, Module1SessionRow};
use super::drone_photo_struct::PhotoMetadata;
use super::photo_query_logic::{
    build_photo_query_spec, normalize_optional_id, sort_photos_deterministic,
    summarize_project_sessions, PhotoQuerySpec, PhotoSessionScope,
};
use super::photo_session_struct::ProjectPhotoSessionsSummary;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{image, session};

/// Finds the newest active session ID that has at least one analysis-ready geotagged image in Module 1.
fn resolve_latest_active_populated_session(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
    include_archived: bool,
) -> Option<String> {
    let query = session::table
        .inner_join(image::table)
        .filter(image::location_lat.is_not_null())
        .filter(image::location_lon.is_not_null())
        .filter(
            image::analysis_ready
                .is_null()
                .or(image::analysis_ready.eq(1)),
        )
        .into_boxed();

    let query = if include_archived {
        query
    } else {
        query.filter(session::status.eq("active"))
    };

    let query = match project_id {
        Some(pid) => query.filter(session::project_id.eq(pid)),
        None => query,
    };

    query
        .order((session::created_at.desc(), session::id.desc()))
        .select(session::id)
        .first::<String>(conn)
        .optional()
        .ok()
        .flatten()
}

/// Loads geotagged images from Module 1's `image` table according to `PhotoQuerySpec`.
fn load_session_images(
    conn: &mut SqliteConnection,
    spec: &PhotoQuerySpec,
) -> Result<Vec<PhotoMetadata>, MapControllerError> {
    let resolved_single_session = match &spec.scope {
        PhotoSessionScope::LatestActivePopulated => {
            match resolve_latest_active_populated_session(
                conn,
                spec.project_id.as_deref(),
                spec.include_archived,
            ) {
                Some(sid) => Some(sid),
                None => return Ok(Vec::new()),
            }
        }
        PhotoSessionScope::Single(sid) => Some(sid.clone()),
        PhotoSessionScope::Multiple(_) | PhotoSessionScope::AllActive => None,
    };

    let query = image::table
        .inner_join(session::table)
        .filter(image::location_lat.is_not_null())
        .filter(image::location_lon.is_not_null())
        .filter(
            image::analysis_ready
                .is_null()
                .or(image::analysis_ready.eq(1)),
        )
        .into_boxed();

    let query = if spec.include_archived {
        query
    } else {
        query.filter(session::status.eq("active"))
    };

    let query = match spec.project_id.as_deref() {
        Some(pid) => query.filter(session::project_id.eq(pid)),
        None => query,
    };

    let query = if let Some(sid) = resolved_single_session.as_deref() {
        query.filter(image::session_id.eq(sid))
    } else if let PhotoSessionScope::Multiple(sids) = &spec.scope {
        query.filter(image::session_id.eq_any(sids))
    } else {
        query
    };

    let rows: Vec<Module1ImageRow> = query
        .order((image::captured_at.desc(), image::id.desc()))
        .select(Module1ImageRow::as_select())
        .load::<Module1ImageRow>(conn)?;

    let photos = rows
        .into_iter()
        .filter_map(Module1ImageRow::into_metadata)
        .collect();

    Ok(sort_photos_deterministic(photos))
}

/// Retrieves a summary of active flight sessions (with geotagged and total photo counts)
/// for a Module 1 project. `archived` sessions are counted separately and hidden.
pub fn get_project_photo_sessions(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
) -> Result<ProjectPhotoSessionsSummary, MapControllerError> {
    let Some(pid) = normalize_optional_id(project_id) else {
        return Ok(ProjectPhotoSessionsSummary::empty(None));
    };

    let session_rows: Vec<Module1SessionRow> = session::table
        .filter(session::project_id.eq(&pid))
        .select(Module1SessionRow::as_select())
        .load::<Module1SessionRow>(conn)?;

    if session_rows.is_empty() {
        return Ok(ProjectPhotoSessionsSummary::empty(Some(pid)));
    }

    let image_rows: Vec<Module1ImageCountRow> = image::table
        .inner_join(session::table)
        .filter(session::project_id.eq(&pid))
        .select(Module1ImageCountRow::as_select())
        .load::<Module1ImageCountRow>(conn)?;

    let raw_sessions = session_rows
        .into_iter()
        .map(Module1SessionRow::into_raw)
        .collect();
    let raw_images: Vec<_> = image_rows
        .into_iter()
        .map(Module1ImageCountRow::into_raw)
        .collect();

    Ok(summarize_project_sessions(
        Some(pid),
        raw_sessions,
        &raw_images,
    ))
}

/// Retrieves geotagged photo metadata from Module 1's source (`image` JOIN `session`)
/// with support for filtering by `project_id`, `session_id`, `session_ids`, latest active session,
/// and automatically hiding `archived` sessions by default.
pub fn get_photos_filtered(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
    session_id: Option<&str>,
    session_ids: Option<&[String]>,
    latest_populated_session_only: bool,
    include_archived: bool,
) -> Result<Vec<PhotoMetadata>, MapControllerError> {
    let spec = build_photo_query_spec(
        project_id,
        session_id,
        session_ids,
        latest_populated_session_only,
        include_archived,
    );
    load_session_images(conn, &spec)
}
