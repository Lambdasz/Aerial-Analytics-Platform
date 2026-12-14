//! Read-only Diesel ORM queries over Module 1's `project`, `session`, and `image` tables
//! for Module 2 target metadata autofill and batch scoping.
//!
//! # Purity
//! - Row decoding (`StoredImageRow::into_model`, `naive_from_db`, `decode_sqlite_flag`) and
//!   `footprint` computation (`modules::module_01::footprint::with_footprint`) are pure.
//! - Query functions perform synchronous reads against `&mut diesel::SqliteConnection`.

use chrono::NaiveDateTime;
use diesel::prelude::*;
use diesel::result::Error as DieselError;
use diesel::sqlite::SqliteConnection;
use uuid::Uuid;

use super::models::ResultStoreError;
use super::schema::{image, project, session};
use crate::models::Image;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::footprint::with_footprint;

impl From<ResultStoreError> for SessionError {
    fn from(err: ResultStoreError) -> Self {
        match err {
            ResultStoreError::Orm(e) => Self::Orm(e),
            ResultStoreError::Connection(msg) | ResultStoreError::InvalidPath(msg) => {
                Self::OrmConnection(msg)
            }
            ResultStoreError::InMemoryUnsupported => Self::OrmConnection(err.to_string()),
            ResultStoreError::LockPoisoned(msg) => Self::LockPoisoned(msg),
        }
    }
}

/// Maps a field decoding error into [`SessionError::Orm`] using Diesel's deserialization variant.
fn decode_err(err: impl std::error::Error + Send + Sync + 'static) -> SessionError {
    SessionError::Orm(DieselError::DeserializationError(Box::new(err)))
}

/// Parses a timezone-naive capture timestamp encoded by Module 1. Pure.
fn naive_from_db(s: &str) -> Result<NaiveDateTime, chrono::ParseError> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f"))
}

/// Decodes a `0`/`1` SQLite integer flag column into `bool`. Pure.
fn decode_sqlite_flag(raw: i64, field: &str) -> Result<bool, SessionError> {
    match raw {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(decode_err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{field} must be 0 or 1, found {other}"),
        ))),
    }
}

/// Read-only Diesel row projection over Module 1's `image` table.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct StoredImageRow {
    id: String,
    session_id: String,
    file_path: String,
    location_lat: Option<f64>,
    location_lon: Option<f64>,
    captured_at: Option<String>,
    gps_altitude_m: Option<f64>,
    width: Option<i64>,
    height: Option<i64>,
    format: Option<String>,
    make: Option<String>,
    camera_model: Option<String>,
    source_path: Option<String>,
    content_hash: Option<String>,
    file_size: Option<i64>,
    raw_sibling_id: Option<String>,
    analysis_ready: Option<i64>,
    blur_score: Option<f64>,
    is_blurry: Option<i64>,
    heading_deg: Option<f64>,
    exposure_status: Option<String>,
    focal_length_mm: Option<f64>,
    focal_length_35mm: Option<i64>,
    relative_altitude_m: Option<f64>,
    gsd_m: Option<f64>,
    gsd_source: Option<String>,
}

impl StoredImageRow {
    /// Converts a stored `image` row into [`Image`], computing `footprint_bounds` via Module 1. Pure.
    fn into_model(self) -> Result<Image, SessionError> {
        let id = Uuid::parse_str(&self.id).map_err(decode_err)?;
        let session_id = Uuid::parse_str(&self.session_id).map_err(decode_err)?;
        let captured_at = self
            .captured_at
            .as_deref()
            .map(naive_from_db)
            .transpose()
            .map_err(decode_err)?;
        let width = self
            .width
            .map(u32::try_from)
            .transpose()
            .map_err(decode_err)?;
        let height = self
            .height
            .map(u32::try_from)
            .transpose()
            .map_err(decode_err)?;
        let file_size = self
            .file_size
            .map(u64::try_from)
            .transpose()
            .map_err(decode_err)?;
        let raw_sibling_id = self
            .raw_sibling_id
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(decode_err)?;
        let analysis_ready = self
            .analysis_ready
            .map(|v| decode_sqlite_flag(v, "analysis_ready"))
            .transpose()?;
        let is_blurry = self
            .is_blurry
            .map(|v| decode_sqlite_flag(v, "is_blurry"))
            .transpose()?;

        Ok(with_footprint(Image {
            id,
            session_id,
            file_path: self.file_path,
            location_lat: self.location_lat,
            location_lon: self.location_lon,
            captured_at,
            gps_altitude_m: self.gps_altitude_m,
            heading_deg: self.heading_deg,
            width,
            height,
            format: self.format,
            make: self.make,
            camera_model: self.camera_model,
            source_path: self.source_path,
            content_hash: self.content_hash,
            file_size,
            raw_sibling_id,
            analysis_ready,
            blur_score: self.blur_score,
            is_blurry,
            exposure_status: self.exposure_status,
            focal_length_mm: self.focal_length_mm,
            focal_length_35mm: self.focal_length_35mm.and_then(|v| u16::try_from(v).ok()),
            relative_altitude_m: self.relative_altitude_m,
            gsd_m: self.gsd_m,
            gsd_source: self.gsd_source,
            footprint_bounds: None,
        }))
    }
}

/// Finds an imported image by its stored library `file_path`. Impure.
pub(crate) fn find_image_by_path(
    conn: &mut SqliteConnection,
    file_path: &str,
) -> Result<Option<Image>, SessionError> {
    let row = image::table
        .filter(image::file_path.eq(file_path))
        .select(StoredImageRow::as_select())
        .first(conn)
        .optional()?;
    row.map(StoredImageRow::into_model).transpose()
}

/// Fetches a project's display name by `project_id`. Impure.
pub(crate) fn get_project_name(
    conn: &mut SqliteConnection,
    project_id: Uuid,
) -> Result<String, SessionError> {
    project::table
        .find(project_id.to_string())
        .select(project::name)
        .first(conn)
        .optional()?
        .ok_or(SessionError::ProjectNotFound { project_id })
}

/// Lists `(session_id, session_name)` pairs for a project in Module 1's capture-date order. Impure.
pub(crate) fn list_project_sessions(
    conn: &mut SqliteConnection,
    project_id: Uuid,
) -> Result<Vec<(Uuid, String)>, SessionError> {
    get_project_name(conn, project_id)?;
    let rows: Vec<(String, String)> = session::table
        .filter(session::project_id.eq(project_id.to_string()))
        .order((
            session::date_start.is_null(),
            session::date_start,
            session::created_at,
        ))
        .select((session::id, session::name))
        .load(conn)?;

    rows.into_iter()
        .map(|(raw_id, name)| Ok((Uuid::parse_str(&raw_id).map_err(decode_err)?, name)))
        .collect()
}

/// Fetches `(session_id, session_name)` for a session by id. Impure.
pub(crate) fn get_session_name(
    conn: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(Uuid, String), SessionError> {
    let name: String = session::table
        .find(session_id.to_string())
        .select(session::name)
        .first(conn)
        .optional()?
        .ok_or(SessionError::NotFound { session_id })?;
    Ok((session_id, name))
}

/// Lists every persisted image belonging to `session_id` ordered by `file_path`. Impure.
pub(crate) fn get_images_by_session(
    conn: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<Vec<Image>, SessionError> {
    image::table
        .filter(image::session_id.eq(session_id.to_string()))
        .order(image::file_path)
        .select(StoredImageRow::as_select())
        .load(conn)?
        .into_iter()
        .map(StoredImageRow::into_model)
        .collect()
}

/// Fetches a single persisted image by `image_id`. Impure.
pub(crate) fn get_image(
    conn: &mut SqliteConnection,
    image_id: Uuid,
) -> Result<Image, SessionError> {
    image::table
        .find(image_id.to_string())
        .select(StoredImageRow::as_select())
        .first(conn)
        .optional()?
        .ok_or(SessionError::ImageNotFound { image_id })?
        .into_model()
}

/// Creates minimal `project`, `session`, and `image` tables in an isolated in-memory
/// Diesel test database matching Module 1's schema.
#[cfg(test)]
pub(crate) fn init_library_tables_for_test(
    conn: &mut SqliteConnection,
) -> Result<(), ResultStoreError> {
    use diesel::connection::SimpleConnection;

    conn.batch_execute(
        "CREATE TABLE IF NOT EXISTS project (
            id          TEXT PRIMARY KEY,
            name        TEXT NOT NULL,
            description TEXT,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS session (
            id          TEXT PRIMARY KEY,
            project_id  TEXT NOT NULL,
            name        TEXT NOT NULL,
            date_start  TEXT,
            date_end    TEXT,
            status      TEXT NOT NULL DEFAULT 'active',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS image (
            id                  TEXT PRIMARY KEY,
            session_id          TEXT NOT NULL,
            file_path           TEXT NOT NULL UNIQUE,
            location_lat        REAL,
            location_lon        REAL,
            captured_at         TEXT,
            gps_altitude_m      REAL,
            width               INTEGER,
            height              INTEGER,
            format              TEXT,
            make                TEXT,
            camera_model        TEXT,
            source_path         TEXT,
            content_hash        TEXT,
            file_size           INTEGER,
            raw_sibling_id      TEXT,
            analysis_ready      INTEGER,
            blur_score          REAL,
            is_blurry           INTEGER,
            heading_deg         REAL,
            exposure_status     TEXT,
            focal_length_mm     REAL,
            focal_length_35mm   INTEGER,
            relative_altitude_m REAL,
            gsd_m               REAL,
            gsd_source          TEXT
        );",
    )?;
    Ok(())
}
