#![allow(dead_code)]

//! Persisted before/after comparisons (`temporal_comparison` + `temporal_comparison_detail`)
//! implemented with Diesel ORM.
//!
//! Keeps `temporal_comparison` schema and `ComparisonRecord` identical so Module 11
//! (`DashboardRepository::list_comparisons`) continues reading it without changes,
//! while `temporal_comparison_detail` preserves unit-typed tree count and density
//! summaries for structured export and Module 11 integration.

use chrono::{SecondsFormat, Utc};
use diesel::prelude::*;
use rusqlite::Connection;
use uuid::Uuid;

use crate::modules::module_10::analysis::MagnitudeLevel;
use crate::modules::module_10::models::change_result::Module11TemporalPayload;
pub use crate::modules::module_10::models::comparison::{ComparisonRecord, NewComparison};
use crate::modules::module_10::repositories::orm_schema::{
    open_orm_connection, temporal_comparison, temporal_comparison_detail,
};

const COMPARISON_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS temporal_comparison (
    id                 TEXT PRIMARY KEY,
    project_id         TEXT,
    before_session_id  TEXT NOT NULL,
    after_session_id   TEXT NOT NULL,
    before_image_id    TEXT NOT NULL,
    after_image_id     TEXT NOT NULL,
    before_date        TEXT NOT NULL,
    after_date         TEXT NOT NULL,
    interval_days      INTEGER NOT NULL,
    metric             TEXT NOT NULL,
    before_value       REAL NOT NULL,
    after_value        REAL NOT NULL,
    delta              REAL NOT NULL,
    magnitude          REAL NOT NULL,
    magnitude_level    TEXT NOT NULL,
    created_at         TEXT NOT NULL
)";

const DETAIL_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS temporal_comparison_detail (
    comparison_id      TEXT PRIMARY KEY,
    detail_json        TEXT NOT NULL,
    created_at         TEXT NOT NULL
)";

/// Diesel ORM row model for `temporal_comparison`.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = temporal_comparison)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct StoredComparisonRow {
    id: String,
    project_id: Option<String>,
    before_session_id: String,
    after_session_id: String,
    before_image_id: String,
    after_image_id: String,
    before_date: String,
    after_date: String,
    interval_days: i64,
    metric: String,
    before_value: f64,
    after_value: f64,
    delta: f64,
    magnitude: f64,
    magnitude_level: String,
    created_at: String,
}

impl From<StoredComparisonRow> for ComparisonRecord {
    fn from(row: StoredComparisonRow) -> Self {
        Self {
            id: row.id,
            project_id: row.project_id,
            before_session_id: row.before_session_id,
            after_session_id: row.after_session_id,
            before_image_id: row.before_image_id,
            after_image_id: row.after_image_id,
            before_date: row.before_date,
            after_date: row.after_date,
            interval_days: row.interval_days,
            metric: row.metric,
            before_value: row.before_value,
            after_value: row.after_value,
            delta: row.delta,
            magnitude: row.magnitude,
            magnitude_level: row.magnitude_level,
            created_at: row.created_at,
        }
    }
}

/// Diesel ORM row model for `temporal_comparison_detail`.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = temporal_comparison_detail)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct StoredComparisonDetailRow {
    comparison_id: String,
    detail_json: String,
    created_at: String,
}

fn orm_to_rusqlite_err(err: impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(err.to_string())))
}

/// Creates comparison tables when missing. Additive migration.
pub fn migrate_comparison_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute(COMPARISON_TABLE_DDL, [])?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_temporal_comparison_project ON temporal_comparison(project_id)",
        [],
    )?;
    conn.execute(DETAIL_TABLE_DDL, [])?;
    Ok(())
}

/// Contract spelling of a magnitude level. Pure.
pub fn magnitude_level_name(level: MagnitudeLevel) -> &'static str {
    match level {
        MagnitudeLevel::Low => "rendah",
        MagnitudeLevel::Medium => "sedang",
        MagnitudeLevel::High => "tinggi",
    }
}

/// Inserts one comparison row into `temporal_comparison` via Diesel ORM. Impure.
pub fn insert_comparison(
    conn: &Connection,
    entry: &NewComparison,
) -> Result<ComparisonRecord, rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let row = StoredComparisonRow {
        id: Uuid::new_v4().to_string(),
        project_id: entry.project_id.clone(),
        before_session_id: entry.before_session_id.clone(),
        after_session_id: entry.after_session_id.clone(),
        before_image_id: entry.before_image_id.clone(),
        after_image_id: entry.after_image_id.clone(),
        before_date: entry.before_date.clone(),
        after_date: entry.after_date.clone(),
        interval_days: entry.interval_days,
        metric: entry.metric.clone(),
        before_value: entry.before_value,
        after_value: entry.after_value,
        delta: entry.delta,
        magnitude: entry.magnitude,
        magnitude_level: entry.magnitude_level.clone(),
        created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
    };
    diesel::insert_into(temporal_comparison::table)
        .values(&row)
        .execute(&mut db)
        .map_err(orm_to_rusqlite_err)?;
    Ok(row.into())
}

/// Persists typed Module 11 multi-metric detail alongside a stored comparison via Diesel ORM. Impure.
pub fn upsert_comparison_detail(
    conn: &Connection,
    comparison_id: &str,
    payload: &Module11TemporalPayload,
) -> Result<(), rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let json_text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let row = StoredComparisonDetailRow {
        comparison_id: comparison_id.to_string(),
        detail_json: json_text.clone(),
        created_at: created_at.clone(),
    };
    diesel::insert_into(temporal_comparison_detail::table)
        .values(&row)
        .on_conflict(temporal_comparison_detail::comparison_id)
        .do_update()
        .set((
            temporal_comparison_detail::detail_json.eq(json_text),
            temporal_comparison_detail::created_at.eq(created_at),
        ))
        .execute(&mut db)
        .map_err(orm_to_rusqlite_err)?;
    Ok(())
}

/// Reads stored typed detail for a comparison ID via Diesel ORM. Impure.
pub fn get_comparison_detail(
    conn: &Connection,
    comparison_id: &str,
) -> Result<Option<Module11TemporalPayload>, rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let stored: Option<String> = temporal_comparison_detail::table
        .filter(temporal_comparison_detail::comparison_id.eq(comparison_id))
        .select(temporal_comparison_detail::detail_json)
        .first(&mut db)
        .optional()
        .map_err(orm_to_rusqlite_err)?;
    Ok(stored.and_then(|text| serde_json::from_str::<Module11TemporalPayload>(&text).ok()))
}

/// Lists comparisons newest first, optionally filtered by project, via Diesel ORM. Impure.
pub fn list_comparisons(
    conn: &Connection,
    project_id: Option<&str>,
    limit: usize,
) -> Result<Vec<ComparisonRecord>, rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let limit = limit.max(1) as i64;
    let rows: Vec<StoredComparisonRow> = match project_id {
        Some(id) => temporal_comparison::table
            .filter(temporal_comparison::project_id.eq(id))
            .order(temporal_comparison::created_at.desc())
            .limit(limit)
            .select(StoredComparisonRow::as_select())
            .load(&mut db)
            .map_err(orm_to_rusqlite_err)?,
        None => temporal_comparison::table
            .order(temporal_comparison::created_at.desc())
            .limit(limit)
            .select(StoredComparisonRow::as_select())
            .load(&mut db)
            .map_err(orm_to_rusqlite_err)?,
    };
    Ok(rows.into_iter().map(ComparisonRecord::from).collect())
}

/// Fetches one comparison by id via Diesel ORM. Impure.
pub fn get_comparison(
    conn: &Connection,
    comparison_id: &str,
) -> Result<Option<ComparisonRecord>, rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let row: Option<StoredComparisonRow> = temporal_comparison::table
        .find(comparison_id)
        .select(StoredComparisonRow::as_select())
        .first(&mut db)
        .optional()
        .map_err(orm_to_rusqlite_err)?;
    Ok(row.map(ComparisonRecord::from))
}

/// Deletes comparisons (and their details) that reference a session via Diesel ORM. Impure.
pub fn delete_for_session(conn: &Connection, session_id: &str) -> Result<usize, rusqlite::Error> {
    let mut db = open_orm_connection(conn).map_err(orm_to_rusqlite_err)?;
    let target_ids: Vec<String> = temporal_comparison::table
        .filter(
            temporal_comparison::before_session_id
                .eq(session_id)
                .or(temporal_comparison::after_session_id.eq(session_id)),
        )
        .select(temporal_comparison::id)
        .load(&mut db)
        .map_err(orm_to_rusqlite_err)?;

    if !target_ids.is_empty() {
        diesel::delete(
            temporal_comparison_detail::table
                .filter(temporal_comparison_detail::comparison_id.eq_any(&target_ids)),
        )
        .execute(&mut db)
        .map_err(orm_to_rusqlite_err)?;
    }

    diesel::delete(
        temporal_comparison::table.filter(
            temporal_comparison::before_session_id
                .eq(session_id)
                .or(temporal_comparison::after_session_id.eq(session_id)),
        ),
    )
    .execute(&mut db)
    .map_err(orm_to_rusqlite_err)
}
