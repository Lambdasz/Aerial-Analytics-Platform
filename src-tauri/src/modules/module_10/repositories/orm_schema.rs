#![allow(dead_code)]

//! Diesel ORM schema definitions and connection helpers for Module 10.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use rusqlite::Connection as RusqliteConnection;

diesel::table! {
    temporal_comparison (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        before_session_id -> Text,
        after_session_id -> Text,
        before_image_id -> Text,
        after_image_id -> Text,
        before_date -> Text,
        after_date -> Text,
        interval_days -> BigInt,
        metric -> Text,
        before_value -> Double,
        after_value -> Double,
        delta -> Double,
        magnitude -> Double,
        magnitude_level -> Text,
        created_at -> Text,
    }
}

diesel::table! {
    temporal_comparison_detail (comparison_id) {
        comparison_id -> Text,
        detail_json -> Text,
        created_at -> Text,
    }
}

diesel::table! {
    project (id) {
        id -> Text,
        name -> Text,
        description -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    session (id) {
        id -> Text,
        project_id -> Text,
        name -> Text,
        date_start -> Nullable<Text>,
        date_end -> Nullable<Text>,
        status -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    image (id) {
        id -> Text,
        session_id -> Text,
        file_path -> Text,
        location_lat -> Nullable<Double>,
        location_lon -> Nullable<Double>,
        captured_at -> Nullable<Text>,
        gps_altitude_m -> Nullable<Double>,
        width -> Nullable<BigInt>,
        height -> Nullable<BigInt>,
        format -> Nullable<Text>,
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
