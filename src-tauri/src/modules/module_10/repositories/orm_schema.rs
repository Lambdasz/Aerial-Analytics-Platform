#![allow(dead_code)]

//! Diesel ORM schema definitions and connection helpers for Module 10.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use rusqlite::Connection as RusqliteConnection;

diesel::table! {
    /// One stored comparison between two flight sessions.
    temporal_comparison (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Baseline session id.
        before_session_id -> Text,
        /// Comparison session id.
        after_session_id -> Text,
        /// Baseline image id.
        before_image_id -> Text,
        /// Comparison image id.
        after_image_id -> Text,
        /// Baseline observation date.
        before_date -> Text,
        /// Comparison observation date.
        after_date -> Text,
        /// Days between the two observations.
        interval_days -> BigInt,
        /// Name of the compared metric.
        metric -> Text,
        /// Baseline value.
        before_value -> Double,
        /// Comparison value.
        after_value -> Double,
        /// Comparison value minus baseline value.
        delta -> Double,
        /// Absolute size of the change.
        magnitude -> Double,
        /// Magnitude class of the change.
        magnitude_level -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
    }
}

diesel::table! {
    /// The full JSON detail of a stored comparison.
    temporal_comparison_detail (comparison_id) {
        /// Id of the comparison.
        comparison_id -> Text,
        /// Comparison detail as JSON.
        detail_json -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
    }
}

diesel::table! {
    /// A project: the top-level container for flight sessions, plots and results.
    project (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Display name.
        name -> Text,
        /// Optional free-text description.
        description -> Nullable<Text>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// A flight session: the photographs taken during one flight, inside a project.
    session (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Text,
        /// Display name.
        name -> Text,
        /// Capture date of the earliest photograph in the session.
        date_start -> Nullable<Text>,
        /// Capture date of the latest photograph in the session.
        date_end -> Nullable<Text>,
        /// Lifecycle status.
        status -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// An imported photograph, copied into the library, with its metadata.
    image (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning flight session id.
        session_id -> Text,
        /// Path of the stored file.
        file_path -> Text,
        /// Latitude in decimal degrees (WGS84).
        location_lat -> Nullable<Double>,
        /// Longitude in decimal degrees (WGS84).
        location_lon -> Nullable<Double>,
        /// Capture time read from EXIF.
        captured_at -> Nullable<Text>,
        /// GPS altitude above sea level, in metres.
        gps_altitude_m -> Nullable<Double>,
        /// Width in pixels.
        width -> Nullable<BigInt>,
        /// Height in pixels.
        height -> Nullable<BigInt>,
        /// File format (for example JPEG or DNG).
        format -> Nullable<Text>,
        /// 1 when a plugin may analyse the image (a JPEG, or a DNG with a JPEG sibling).
        analysis_ready -> Nullable<BigInt>,
    }
}

/// Opens a Diesel `SqliteConnection` pointing at the same SQLite database file as `conn`.
pub fn open_orm_connection(conn: &RusqliteConnection) -> Result<SqliteConnection, String> {
    let db_path = conn
        .path()
        .filter(|path| !path.is_empty())
        .ok_or_else(|| "SQLite database must be file-backed for Diesel ORM access".to_string())?;
    let mut orm_conn =
        SqliteConnection::establish(db_path).map_err(|err| format!("ORM connect error: {err}"))?;
    orm_conn
        .batch_execute("PRAGMA busy_timeout = 5000;")
        .map_err(|err| format!("ORM pragma error: {err}"))?;
    Ok(orm_conn)
}
