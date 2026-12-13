//! Temporary backward-compatibility adapter for callers still holding `&rusqlite::Connection`.
//!
//! Internal `plugin_manager` callers migrate to [`super::ResultStore`] in Task 2,
//! after which Task 3 replaces these wrappers with pure Diesel delegation.

use std::collections::HashMap;

use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::models::{extract_artifact_ref, ImagePluginResult, StoredArtifact};

const RESULT_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS plugin_image_result (
    id           TEXT PRIMARY KEY,
    image_id     TEXT NOT NULL,
    session_id   TEXT,
    plugin_id    TEXT NOT NULL,
    execution_id TEXT,
    metrics      TEXT NOT NULL,
    artifacts    TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    UNIQUE(image_id, plugin_id)
)";

const RESULT_COLUMNS: &str =
    "id, image_id, session_id, plugin_id, execution_id, metrics, artifacts, created_at";

pub fn migrate_result_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute(RESULT_TABLE_DDL, [])?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_plugin_image_result_image ON plugin_image_result(image_id)",
        [],
    )?;
    Ok(())
}

fn row_to_result(row: &Row) -> rusqlite::Result<ImagePluginResult> {
    let metrics: String = row.get(5)?;
    let artifacts: String = row.get(6)?;
    Ok(ImagePluginResult {
        id: row.get(0)?,
        image_id: row.get(1)?,
        session_id: row.get(2)?,
        plugin_id: row.get(3)?,
        execution_id: row.get(4)?,
        metrics: serde_json::from_str(&metrics).unwrap_or(Value::Object(Map::new())),
        artifacts: serde_json::from_str(&artifacts).unwrap_or(Value::Object(Map::new())),
        created_at: row.get(7)?,
    })
}

pub fn upsert_result(
    conn: &Connection,
    image_id: &str,
    session_id: Option<&str>,
    plugin_id: &str,
    execution_id: Option<&str>,
    metrics: &Value,
    artifacts: &Value,
) -> Result<ImagePluginResult, rusqlite::Error> {
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let record = ImagePluginResult {
        id: Uuid::new_v4().to_string(),
        image_id: image_id.to_string(),
        session_id: session_id.map(str::to_string),
        plugin_id: plugin_id.to_string(),
        execution_id: execution_id.map(str::to_string),
        metrics: metrics.clone(),
        artifacts: artifacts.clone(),
        created_at,
    };
    conn.execute(
        "INSERT INTO plugin_image_result (id, image_id, session_id, plugin_id, execution_id, metrics, artifacts, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(image_id, plugin_id) DO UPDATE SET
            session_id = excluded.session_id,
            execution_id = excluded.execution_id,
            metrics = excluded.metrics,
            artifacts = excluded.artifacts,
            created_at = excluded.created_at",
        params![
            record.id,
            record.image_id,
            record.session_id,
            record.plugin_id,
            record.execution_id,
            serde_json::to_string(&record.metrics).unwrap_or_else(|_| "{}".to_string()),
            serde_json::to_string(&record.artifacts).unwrap_or_else(|_| "{}".to_string()),
            record.created_at,
        ],
    )?;
    latest_for_image(conn, image_id)?
        .into_iter()
        .next()
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn latest_for_image(
    conn: &Connection,
    image_id: &str,
) -> Result<Vec<ImagePluginResult>, rusqlite::Error> {
    let mut statement = conn.prepare(&format!(
        "SELECT {RESULT_COLUMNS} FROM plugin_image_result WHERE image_id = ?1 \
         ORDER BY created_at DESC"
    ))?;
    let rows = statement
        .query_map(params![image_id], row_to_result)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn latest_metric(
    conn: &Connection,
    image_id: &str,
    keys: &[&str],
) -> Result<Option<(f64, String)>, rusqlite::Error> {
    let results = latest_for_image(conn, image_id)?;
    for key in keys {
        for result in &results {
            if let Some(value) = result.metrics.get(*key).and_then(Value::as_f64) {
                return Ok(Some((value, result.plugin_id.clone())));
            }
        }
    }
    Ok(None)
}

pub fn latest_artifact(
    conn: &Connection,
    image_id: &str,
    keys: &[&str],
    format_prefix: &str,
) -> Result<Option<String>, rusqlite::Error> {
    let results = latest_for_image(conn, image_id)?;
    for key in keys {
        for result in &results {
            if let Some(found) = extract_artifact_ref(&result.artifacts, key, Some(format_prefix)) {
                return Ok(Some(found.file_path));
            }
        }
    }
    Ok(None)
}

pub fn latest_artifact_for_plugin(
    conn: &Connection,
    image_id: &str,
    plugin_id: &str,
    artifact_key: &str,
    format_prefix: Option<&str>,
) -> Result<Option<String>, rusqlite::Error> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT artifacts FROM plugin_image_result WHERE image_id = ?1 AND plugin_id = ?2 LIMIT 1",
            params![image_id, plugin_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|artifacts| extract_artifact_ref(&artifacts, artifact_key, format_prefix))
        .map(|found| found.file_path))
}

pub fn stored_artifacts_for_images(
    conn: &Connection,
    image_ids: &[String],
    plugin_id: &str,
    artifact_key: &str,
    format_prefix: Option<&str>,
) -> Result<HashMap<String, StoredArtifact>, rusqlite::Error> {
    if image_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut stmt = conn.prepare(
        "SELECT artifacts FROM plugin_image_result WHERE image_id = ?1 AND plugin_id = ?2 LIMIT 1",
    )?;
    let mut found = HashMap::new();
    for image_id in image_ids {
        let raw: Option<String> = stmt
            .query_row(params![image_id, plugin_id], |row| row.get(0))
            .optional()?;
        if let Some(entry) = raw
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|artifacts| extract_artifact_ref(&artifacts, artifact_key, format_prefix))
        {
            found.insert(image_id.clone(), entry);
        }
    }
    Ok(found)
}

pub fn all_artifacts(conn: &Connection) -> Result<Vec<Value>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT artifacts FROM plugin_image_result")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for text in rows {
        if let Ok(value) = serde_json::from_str::<Value>(&text?) {
            out.push(value);
        }
    }
    Ok(out)
}

pub fn delete_for_image(conn: &Connection, image_id: &str) -> Result<usize, rusqlite::Error> {
    conn.execute(
        "DELETE FROM plugin_image_result WHERE image_id = ?1",
        params![image_id],
    )
}
