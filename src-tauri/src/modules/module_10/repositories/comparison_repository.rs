#![allow(dead_code)]

//! Persisted before/after comparisons (`temporal_comparison` + `temporal_comparison_detail`).
//!
//! Keeps `temporal_comparison` schema and `ComparisonRecord` identical so Module 11
//! (`DashboardRepository::list_comparisons`) continues reading it without changes,
//! while `temporal_comparison_detail` preserves unit-typed tree count and density
//! summaries for structured export and future Module 11 integration.

use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, Params, Row};
use uuid::Uuid;

use crate::modules::module_10::analysis::MagnitudeLevel;
use crate::modules::module_10::models::change_result::Module11TemporalPayload;
pub use crate::modules::module_10::models::comparison::{ComparisonRecord, NewComparison};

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

const COMPARISON_COLUMNS: &str = "id, project_id, before_session_id, after_session_id, \
    before_image_id, after_image_id, before_date, after_date, interval_days, metric, \
    before_value, after_value, delta, magnitude, magnitude_level, created_at";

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

fn row_to_comparison(row: &Row<'_>) -> rusqlite::Result<ComparisonRecord> {
    Ok(ComparisonRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        before_session_id: row.get(2)?,
        after_session_id: row.get(3)?,
        before_image_id: row.get(4)?,
        after_image_id: row.get(5)?,
        before_date: row.get(6)?,
        after_date: row.get(7)?,
        interval_days: row.get(8)?,
        metric: row.get(9)?,
        before_value: row.get(10)?,
        after_value: row.get(11)?,
        delta: row.get(12)?,
        magnitude: row.get(13)?,
        magnitude_level: row.get(14)?,
        created_at: row.get(15)?,
    })
}

/// Reusable parameterized reader over `temporal_comparison`.
fn query_comparisons<P: Params>(
    conn: &Connection,
    clause: &str,
    parameters: P,
) -> Result<Vec<ComparisonRecord>, rusqlite::Error> {
    let sql = format!("SELECT {COMPARISON_COLUMNS} FROM temporal_comparison {clause}");
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(parameters, row_to_comparison)?;
    rows.collect()
}

/// Inserts one comparison row into `temporal_comparison`. Impure.
pub fn insert_comparison(
    conn: &Connection,
    entry: &NewComparison,
) -> Result<ComparisonRecord, rusqlite::Error> {
    let record = ComparisonRecord {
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
    conn.execute(
        &format!(
            "INSERT INTO temporal_comparison ({COMPARISON_COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
        ),
        params![
            record.id,
            record.project_id,
            record.before_session_id,
            record.after_session_id,
            record.before_image_id,
            record.after_image_id,
            record.before_date,
            record.after_date,
            record.interval_days,
            record.metric,
            record.before_value,
            record.after_value,
            record.delta,
            record.magnitude,
            record.magnitude_level,
            record.created_at,
        ],
    )?;
    Ok(record)
}

/// Persists typed Module 11 multi-metric detail alongside a stored comparison. Impure.
pub fn upsert_comparison_detail(
    conn: &Connection,
    comparison_id: &str,
    payload: &Module11TemporalPayload,
) -> Result<(), rusqlite::Error> {
    let json_text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    conn.execute(
        "INSERT INTO temporal_comparison_detail (comparison_id, detail_json, created_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(comparison_id) DO UPDATE SET
            detail_json = excluded.detail_json,
            created_at = excluded.created_at",
        params![comparison_id, json_text, created_at],
    )?;
    Ok(())
}

/// Reads stored typed detail for a comparison ID when present. Impure.
pub fn get_comparison_detail(
    conn: &Connection,
    comparison_id: &str,
) -> Result<Option<Module11TemporalPayload>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT detail_json FROM temporal_comparison_detail WHERE comparison_id = ?1 LIMIT 1",
    )?;
    let mut rows = stmt.query_map(params![comparison_id], |row| row.get::<_, String>(0))?;
    match rows.next() {
        Some(Ok(text)) => Ok(serde_json::from_str::<Module11TemporalPayload>(&text).ok()),
        Some(Err(err)) => Err(err),
        None => Ok(None),
    }
}

/// Lists comparisons newest first, optionally filtered by project. Impure.
pub fn list_comparisons(
    conn: &Connection,
    project_id: Option<&str>,
    limit: usize,
) -> Result<Vec<ComparisonRecord>, rusqlite::Error> {
    let limit = limit.max(1) as i64;
    match project_id {
        Some(id) => query_comparisons(
            conn,
            "WHERE project_id = ?1 ORDER BY created_at DESC LIMIT ?2",
            params![id, limit],
        ),
        None => query_comparisons(conn, "ORDER BY created_at DESC LIMIT ?1", params![limit]),
    }
}

/// Fetches one comparison by id. Impure.
pub fn get_comparison(
    conn: &Connection,
    comparison_id: &str,
) -> Result<Option<ComparisonRecord>, rusqlite::Error> {
    Ok(
        query_comparisons(conn, "WHERE id = ?1 LIMIT 1", params![comparison_id])?
            .into_iter()
            .next(),
    )
}

/// Deletes comparisons (and their details) that reference a session. Impure.
pub fn delete_for_session(conn: &Connection, session_id: &str) -> Result<usize, rusqlite::Error> {
    conn.execute(
        "DELETE FROM temporal_comparison_detail
         WHERE comparison_id IN (
            SELECT id FROM temporal_comparison WHERE before_session_id = ?1 OR after_session_id = ?1
         )",
        params![session_id],
    )?;
    conn.execute(
        "DELETE FROM temporal_comparison WHERE before_session_id = ?1 OR after_session_id = ?1",
        params![session_id],
    )
}
