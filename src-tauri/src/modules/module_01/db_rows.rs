//! Decode SQLite rows into the models shared with commands and other modules.

use diesel::deserialize::{self, FromSql};
use diesel::sql_types::{is_nullable::NotNull, BigInt, Double, Nullable, SqlType, Text};
use diesel::sqlite::{Sqlite, SqliteType, SqliteValue};
use diesel::{Queryable, Selectable};
use rusqlite::Row;
use uuid::Uuid;

use crate::models::{Image, Project, Session, SessionStatus};

use super::flight_session::naive_from_db;
use super::orm::schema;

// SQLite can store values of other types in these columns. Reject them
// before Diesel's SQLite accessors can silently coerce them.
#[derive(diesel::deserialize::FromSqlRow)]
pub(super) struct Checked<T>(T);

impl FromSql<Text, Sqlite> for Checked<String> {
    fn from_sql(value: SqliteValue<'_, '_, '_>) -> deserialize::Result<Self> {
        if value.value_type() != Some(SqliteType::Text) {
            return Err("expected SQLite text".into());
        }
        <String as FromSql<Text, Sqlite>>::from_sql(value).map(Self)
    }
}

impl FromSql<BigInt, Sqlite> for Checked<i64> {
    fn from_sql(mut value: SqliteValue<'_, '_, '_>) -> deserialize::Result<Self> {
        if value.value_type() != Some(SqliteType::Long) {
            return Err("expected SQLite integer".into());
        }
        Ok(Self(value.read_long()))
    }
}

impl FromSql<Double, Sqlite> for Checked<f64> {
    fn from_sql(mut value: SqliteValue<'_, '_, '_>) -> deserialize::Result<Self> {
        if !matches!(
            value.value_type(),
            Some(SqliteType::Long | SqliteType::Double)
        ) {
            return Err("expected SQLite number".into());
        }
        Ok(Self(value.read_double()))
    }
}

impl<ST, T> FromSql<Nullable<ST>, Sqlite> for Checked<Option<T>>
where
    ST: SqlType<IsNull = NotNull>,
    Checked<T>: FromSql<ST, Sqlite>,
{
    fn from_sql(value: SqliteValue<'_, '_, '_>) -> deserialize::Result<Self> {
        Ok(Self(Some(Checked::<T>::from_sql(value)?.0)))
    }

    fn from_nullable_sql(value: Option<SqliteValue<'_, '_, '_>>) -> deserialize::Result<Self> {
        match value {
            Some(value) => Self::from_sql(value),
            None => Ok(Self(None)),
        }
    }
}

macro_rules! checked_fields {
    ($($ty:ty),+) => {
        $(impl From<Checked<$ty>> for $ty {
            fn from(value: Checked<$ty>) -> Self {
                value.0
            }
        })+
    };
}

checked_fields!(String, Option<String>, Option<i64>, Option<f64>);

#[derive(Queryable, Selectable)]
#[diesel(table_name = schema::project)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct StoredProject {
    #[diesel(deserialize_as = Checked<String>)]
    id: String,
    #[diesel(deserialize_as = Checked<String>)]
    name: String,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    description: Option<String>,
    #[diesel(deserialize_as = Checked<String>)]
    created_at: String,
    #[diesel(deserialize_as = Checked<String>)]
    updated_at: String,
}

impl StoredProject {
    pub(super) fn from_sqlite(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
        })
    }

    pub(super) fn into_model(self) -> rusqlite::Result<Project> {
        let Self {
            id,
            name,
            description,
            created_at,
            updated_at,
        } = self;

        Ok(Project {
            id: Uuid::parse_str(&id)
                .map_err(|e| conversion_err(0, rusqlite::types::Type::Text, e))?,
            name,
            description,
            created_at: created_at
                .parse()
                .map_err(|e| conversion_err(3, rusqlite::types::Type::Text, e))?,
            updated_at: updated_at
                .parse()
                .map_err(|e| conversion_err(4, rusqlite::types::Type::Text, e))?,
        })
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = schema::session)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct StoredSession {
    #[diesel(deserialize_as = Checked<String>)]
    id: String,
    #[diesel(deserialize_as = Checked<String>)]
    project_id: String,
    #[diesel(deserialize_as = Checked<String>)]
    name: String,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    date_start: Option<String>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    date_end: Option<String>,
    #[diesel(deserialize_as = Checked<String>)]
    status: String,
    #[diesel(deserialize_as = Checked<String>)]
    created_at: String,
    #[diesel(deserialize_as = Checked<String>)]
    updated_at: String,
}

impl StoredSession {
    pub(super) fn from_sqlite(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            date_start: row.get(3)?,
            date_end: row.get(4)?,
            status: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
        })
    }

    pub(super) fn into_model(self) -> rusqlite::Result<Session> {
        let Self {
            id,
            project_id,
            name,
            date_start,
            date_end,
            status,
            created_at,
            updated_at,
        } = self;

        Ok(Session {
            id: Uuid::parse_str(&id)
                .map_err(|err| conversion_err(0, rusqlite::types::Type::Text, err))?,
            project_id: Uuid::parse_str(&project_id)
                .map_err(|err| conversion_err(1, rusqlite::types::Type::Text, err))?,
            name,
            date_start: date_start
                .map(|value| {
                    naive_from_db(&value)
                        .map_err(|e| conversion_err(3, rusqlite::types::Type::Text, e))
                })
                .transpose()?,
            date_end: date_end
                .map(|value| {
                    naive_from_db(&value)
                        .map_err(|e| conversion_err(4, rusqlite::types::Type::Text, e))
                })
                .transpose()?,
            status: SessionStatus::from_db(&status).ok_or_else(|| {
                conversion_err(
                    5,
                    rusqlite::types::Type::Text,
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("unknown session status {status:?}"),
                    ),
                )
            })?,
            created_at: created_at
                .parse()
                .map_err(|e| conversion_err(6, rusqlite::types::Type::Text, e))?,
            updated_at: updated_at
                .parse()
                .map_err(|e| conversion_err(7, rusqlite::types::Type::Text, e))?,
        })
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = schema::image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct StoredImage {
    #[diesel(deserialize_as = Checked<String>)]
    id: String,
    #[diesel(deserialize_as = Checked<String>)]
    session_id: String,
    #[diesel(deserialize_as = Checked<String>)]
    file_path: String,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    location_lat: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    location_lon: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    captured_at: Option<String>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    gps_altitude_m: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    width: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    height: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    format: Option<String>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    make: Option<String>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    camera_model: Option<String>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    source_path: Option<String>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    content_hash: Option<String>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    file_size: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    raw_sibling_id: Option<String>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    analysis_ready: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    blur_score: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    is_blurry: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    heading_deg: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    exposure_status: Option<String>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    focal_length_mm: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<i64>>)]
    focal_length_35mm: Option<i64>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    relative_altitude_m: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<f64>>)]
    gsd_m: Option<f64>,
    #[diesel(deserialize_as = Checked<Option<String>>)]
    gsd_source: Option<String>,
}

impl StoredImage {
    pub(super) fn from_sqlite(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            session_id: row.get(1)?,
            file_path: row.get(2)?,
            location_lat: row.get(3)?,
            location_lon: row.get(4)?,
            captured_at: row.get(5)?,
            gps_altitude_m: row.get(6)?,
            width: row.get(7)?,
            height: row.get(8)?,
            format: row.get(9)?,
            make: row.get(10)?,
            camera_model: row.get(11)?,
            source_path: row.get(12)?,
            content_hash: row.get(13)?,
            file_size: row.get(14)?,
            raw_sibling_id: row.get(15)?,
            analysis_ready: row.get(16)?,
            blur_score: row.get(17)?,
            is_blurry: row.get(18)?,
            heading_deg: row.get(19)?,
            exposure_status: row.get(20)?,
            focal_length_mm: row.get(21)?,
            focal_length_35mm: row.get(22)?,
            relative_altitude_m: row.get(23)?,
            gsd_m: row.get(24)?,
            gsd_source: row.get(25)?,
        })
    }

    pub(super) fn into_model(self) -> rusqlite::Result<Image> {
        let Self {
            id,
            session_id,
            file_path,
            location_lat,
            location_lon,
            captured_at,
            gps_altitude_m,
            width,
            height,
            format,
            make,
            camera_model,
            source_path,
            content_hash,
            file_size,
            raw_sibling_id,
            analysis_ready,
            blur_score,
            is_blurry,
            heading_deg,
            exposure_status,
            focal_length_mm,
            focal_length_35mm,
            relative_altitude_m,
            gsd_m,
            gsd_source,
        } = self;

        let captured_at = captured_at
            .map(|s| {
                naive_from_db(&s).map_err(|e| conversion_err(5, rusqlite::types::Type::Text, e))
            })
            .transpose()?;
        // Width/height are written by `insert_image` from `u32`, so any stored
        // value outside `u32` range is corrupt data, not a missing value.
        let width = width
            .map(|v| {
                u32::try_from(v).map_err(|e| conversion_err(7, rusqlite::types::Type::Integer, e))
            })
            .transpose()?;
        let height = height
            .map(|v| {
                u32::try_from(v).map_err(|e| conversion_err(8, rusqlite::types::Type::Integer, e))
            })
            .transpose()?;
        // Written from `u64`; a negative or non-representable value is corruption.
        let file_size = file_size
            .map(|v| {
                u64::try_from(v).map_err(|e| conversion_err(14, rusqlite::types::Type::Integer, e))
            })
            .transpose()?;
        let raw_sibling_id = raw_sibling_id
            .map(|raw| {
                Uuid::parse_str(&raw)
                    .map_err(|e| conversion_err(15, rusqlite::types::Type::Text, e))
            })
            .transpose()?;
        // Stored as 0/1; anything else is not a boolean this code wrote.
        let analysis_ready = analysis_ready
            .map(|v| match v {
                0 => Ok(false),
                1 => Ok(true),
                other => Err(conversion_err(
                    16,
                    rusqlite::types::Type::Integer,
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("analysis_ready must be 0 or 1, found {other}"),
                    ),
                )),
            })
            .transpose()?;
        // Stored as 0/1; anything else is not a boolean this code wrote.
        let is_blurry = is_blurry
            .map(|v| match v {
                0 => Ok(false),
                1 => Ok(true),
                other => Err(conversion_err(
                    18,
                    rusqlite::types::Type::Integer,
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("is_blurry must be 0 or 1, found {other}"),
                    ),
                )),
            })
            .transpose()?;

        Ok(super::footprint::with_footprint(Image {
            id: Uuid::parse_str(&id)
                .map_err(|err| conversion_err(0, rusqlite::types::Type::Text, err))?,
            session_id: Uuid::parse_str(&session_id)
                .map_err(|err| conversion_err(1, rusqlite::types::Type::Text, err))?,
            file_path,
            location_lat,
            location_lon,
            captured_at,
            gps_altitude_m,
            width,
            height,
            format,
            make,
            camera_model,
            source_path,
            content_hash,
            file_size,
            raw_sibling_id,
            analysis_ready,
            blur_score,
            heading_deg,
            is_blurry,
            exposure_status,
            focal_length_mm,
            // An out-of-range value was not written by this code; drop it
            // rather than fail the whole row over an optional camera tag.
            focal_length_35mm: focal_length_35mm.and_then(|v| u16::try_from(v).ok()),
            relative_altitude_m,
            gsd_m,
            gsd_source,
            footprint_bounds: None,
        }))
    }
}

/// Wraps a parse error (UUID or `NaiveDateTime`) as a proper
/// `rusqlite::Error::FromSqlConversionFailure` for a given column, so
/// callers get a real `rusqlite::Error` instead of a made-up variant.
fn conversion_err(
    col: usize,
    ty: rusqlite::types::Type,
    err: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(col, ty, Box::new(err))
}
