//! Imperative Diesel ORM queries over `&mut diesel::SqliteConnection` for `plugin_image_result`.
//!
//! # Purity
//! Impure: executes typed Diesel queries and DDL migrations against an open SQLite connection.

use std::collections::HashMap;

use chrono::{SecondsFormat, Utc};
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel::upsert::excluded;
use serde_json::Value;
use uuid::Uuid;

use super::models::{
    extract_artifact_ref, select_latest_artifact, select_latest_metric, ImagePluginResult,
    NewPluginImageResult, ResultStoreError, StoredArtifact, StoredPluginImageResult,
};
use super::schema::plugin_image_result;

/// Safe chunk size under SQLite's historical 999 bind-parameter limit, leaving room for `plugin_id`.
const SQLITE_IN_CHUNK_SIZE: usize = 900;

/// Idempotent additive DDL for `plugin_image_result` and its `image_id` index.
const RESULT_SCHEMA_DDL: &str = "
CREATE TABLE IF NOT EXISTS plugin_image_result (
    id           TEXT PRIMARY KEY,
    image_id     TEXT NOT NULL,
    session_id   TEXT,
    plugin_id    TEXT NOT NULL,
    execution_id TEXT,
    metrics      TEXT NOT NULL,
    artifacts    TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    UNIQUE(image_id, plugin_id)
);
CREATE INDEX IF NOT EXISTS idx_plugin_image_result_image
    ON plugin_image_result(image_id);
";

/// Creates the `plugin_image_result` table and index when missing. Additive migration.
pub(crate) fn migrate_result_schema(conn: &mut SqliteConnection) -> Result<(), ResultStoreError> {
    conn.batch_execute(RESULT_SCHEMA_DDL)?;
    Ok(())
}

/// Stores (or refreshes) the latest run of one plugin for one image and returns that exact row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn upsert_result(
    conn: &mut SqliteConnection,
    image_id: &str,
    session_id: Option<&str>,
    plugin_id: &str,
    execution_id: Option<&str>,
    metrics: &Value,
    artifacts: &Value,
) -> Result<ImagePluginResult, ResultStoreError> {
    let id = Uuid::new_v4().to_string();
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let metrics_json = serde_json::to_string(metrics).unwrap_or_else(|_| "{}".to_string());
    let artifacts_json = serde_json::to_string(artifacts).unwrap_or_else(|_| "{}".to_string());

    let new_row = NewPluginImageResult {
        id: &id,
        image_id,
        session_id,
        plugin_id,
        execution_id,
        metrics: &metrics_json,
        artifacts: &artifacts_json,
        created_at: &created_at,
    };

    diesel::insert_into(plugin_image_result::table)
        .values(&new_row)
        .on_conflict((
            plugin_image_result::image_id,
            plugin_image_result::plugin_id,
        ))
        .do_update()
        .set((
            plugin_image_result::session_id.eq(excluded(plugin_image_result::session_id)),
            plugin_image_result::execution_id.eq(excluded(plugin_image_result::execution_id)),
            plugin_image_result::metrics.eq(excluded(plugin_image_result::metrics)),
            plugin_image_result::artifacts.eq(excluded(plugin_image_result::artifacts)),
            plugin_image_result::created_at.eq(excluded(plugin_image_result::created_at)),
        ))
        .execute(conn)?;

    plugin_image_result::table
        .filter(plugin_image_result::image_id.eq(image_id))
        .filter(plugin_image_result::plugin_id.eq(plugin_id))
        .select(StoredPluginImageResult::as_select())
        .first(conn)
        .map(StoredPluginImageResult::into_result)
        .map_err(ResultStoreError::from)
}

/// Lists every stored result for one image, newest first.
pub(crate) fn latest_for_image(
    conn: &mut SqliteConnection,
    image_id: &str,
) -> Result<Vec<ImagePluginResult>, ResultStoreError> {
    let rows = plugin_image_result::table
        .filter(plugin_image_result::image_id.eq(image_id))
        .order(plugin_image_result::created_at.desc())
        .select(StoredPluginImageResult::as_select())
        .load(conn)?;

    Ok(rows
        .into_iter()
        .map(StoredPluginImageResult::into_result)
        .collect())
}

/// Latest stored numeric metric for one image, searched across plugins by key priority.
pub(crate) fn latest_metric(
    conn: &mut SqliteConnection,
    image_id: &str,
    keys: &[&str],
) -> Result<Option<(f64, String)>, ResultStoreError> {
    let results = latest_for_image(conn, image_id)?;
    Ok(select_latest_metric(&results, keys))
}

/// Latest artifact path for one image whose key and format prefix match.
pub(crate) fn latest_artifact(
    conn: &mut SqliteConnection,
    image_id: &str,
    keys: &[&str],
    format_prefix: &str,
) -> Result<Option<String>, ResultStoreError> {
    let results = latest_for_image(conn, image_id)?;
    Ok(select_latest_artifact(&results, keys, format_prefix))
}

/// Latest stored artifact path emitted by a specific `plugin_id` for `image_id`.
pub(crate) fn latest_artifact_for_plugin(
    conn: &mut SqliteConnection,
    image_id: &str,
    plugin_id: &str,
    artifact_key: &str,
    format_prefix: Option<&str>,
) -> Result<Option<String>, ResultStoreError> {
    let raw: Option<String> = plugin_image_result::table
        .filter(plugin_image_result::image_id.eq(image_id))
        .filter(plugin_image_result::plugin_id.eq(plugin_id))
        .select(plugin_image_result::artifacts)
        .first(conn)
        .optional()?;

    Ok(raw
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|artifacts| extract_artifact_ref(&artifacts, artifact_key, format_prefix))
        .map(|found| found.file_path))
}

/// Chunked batch lookup of stored `artifact_key` descriptors emitted by `plugin_id`
/// across `image_ids`, avoiding N+1 queries and staying under SQLite's bind limit.
pub(crate) fn stored_artifacts_for_images(
    conn: &mut SqliteConnection,
    image_ids: &[String],
    plugin_id: &str,
    artifact_key: &str,
    format_prefix: Option<&str>,
) -> Result<HashMap<String, StoredArtifact>, ResultStoreError> {
    if image_ids.is_empty() {
        return Ok(HashMap::new());
    }

    image_ids.chunks(SQLITE_IN_CHUNK_SIZE).try_fold(
        HashMap::new(),
        |mut found, chunk| -> Result<HashMap<String, StoredArtifact>, ResultStoreError> {
            let rows: Vec<(String, String)> = plugin_image_result::table
                .filter(plugin_image_result::plugin_id.eq(plugin_id))
                .filter(plugin_image_result::image_id.eq_any(chunk))
                .select((
                    plugin_image_result::image_id,
                    plugin_image_result::artifacts,
                ))
                .load(conn)?;

            found.extend(rows.into_iter().filter_map(|(img_id, raw)| {
                let artifacts = serde_json::from_str::<Value>(&raw).ok()?;
                let entry = extract_artifact_ref(&artifacts, artifact_key, format_prefix)?;
                Some((img_id, entry))
            }));
            Ok(found)
        },
    )
}

/// Returns the parsed `artifacts` JSON object of every stored result, skipping rows
/// whose JSON cannot be parsed.
pub(crate) fn all_artifacts(conn: &mut SqliteConnection) -> Result<Vec<Value>, ResultStoreError> {
    let raw_rows: Vec<String> = plugin_image_result::table
        .select(plugin_image_result::artifacts)
        .load(conn)?;

    Ok(raw_rows
        .into_iter()
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .collect())
}

/// Deletes stored plugin results for an image.
pub(crate) fn delete_for_image(
    conn: &mut SqliteConnection,
    image_id: &str,
) -> Result<usize, ResultStoreError> {
    diesel::delete(plugin_image_result::table.filter(plugin_image_result::image_id.eq(image_id)))
        .execute(conn)
        .map_err(ResultStoreError::from)
}
