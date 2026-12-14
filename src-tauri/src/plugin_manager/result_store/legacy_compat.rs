//! Isolated Diesel-backed compatibility adapter for external callers
//! (`module_09`, `module_10`, `module_11`) that still hold `&rusqlite::Connection`.
//!
//! Zero raw SQLite queries live here: every function extracts the underlying file
//! path from `conn.path()`, opens a Diesel `SqliteConnection` with `busy_timeout = 5000`,
//! and delegates directly to [`super::queries`]. In-memory `&rusqlite::Connection`
//! handles cannot be shared across connections and fail with
//! [`ResultStoreError::InMemoryUnsupported`].

use diesel::connection::SimpleConnection;
use diesel::sqlite::SqliteConnection;
use diesel::Connection as _;
use rusqlite::Connection;
use serde_json::Value;

use super::models::{ImagePluginResult, ResultStoreError};
use super::queries;

const COMPAT_PRAGMAS_SQL: &str = "PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;";

fn open_compat_connection(db_path: &str) -> Result<SqliteConnection, ResultStoreError> {
    let mut conn = SqliteConnection::establish(db_path)
        .map_err(|err| ResultStoreError::Connection(format!("'{db_path}': {err}")))?;
    conn.batch_execute(COMPAT_PRAGMAS_SQL)?;
    Ok(conn)
}

fn with_diesel_for<T>(
    conn: &Connection,
    operation: impl FnOnce(&mut SqliteConnection) -> Result<T, ResultStoreError>,
) -> Result<T, ResultStoreError> {
    let path = conn
        .path()
        .filter(|path| !path.is_empty())
        .ok_or(ResultStoreError::InMemoryUnsupported)?;
    let mut diesel_conn = open_compat_connection(path)?;
    operation(&mut diesel_conn)
}

/// Creates the `plugin_image_result` table and index when missing via Diesel.
pub fn migrate_result_schema(conn: &Connection) -> Result<(), ResultStoreError> {
    with_diesel_for(conn, queries::migrate_result_schema)
}

/// Stores (or refreshes) the latest run of one plugin for one image via Diesel.
#[allow(clippy::too_many_arguments)]
pub fn upsert_result(
    conn: &Connection,
    image_id: &str,
    session_id: Option<&str>,
    plugin_id: &str,
    execution_id: Option<&str>,
    metrics: &Value,
    artifacts: &Value,
) -> Result<ImagePluginResult, ResultStoreError> {
    with_diesel_for(conn, |orm| {
        queries::upsert_result(
            orm,
            image_id,
            session_id,
            plugin_id,
            execution_id,
            metrics,
            artifacts,
        )
    })
}

/// Every stored result for one image, newest first, via Diesel.
pub fn latest_for_image(
    conn: &Connection,
    image_id: &str,
) -> Result<Vec<ImagePluginResult>, ResultStoreError> {
    with_diesel_for(conn, |orm| queries::latest_for_image(orm, image_id))
}

/// Latest stored metric value for one image searched across plugins by key priority via Diesel.
pub fn latest_metric(
    conn: &Connection,
    image_id: &str,
    keys: &[&str],
) -> Result<Option<(f64, String)>, ResultStoreError> {
    with_diesel_for(conn, |orm| queries::latest_metric(orm, image_id, keys))
}

/// Latest artifact path for one image whose key and format prefix match via Diesel.
pub fn latest_artifact(
    conn: &Connection,
    image_id: &str,
    keys: &[&str],
    format_prefix: &str,
) -> Result<Option<String>, ResultStoreError> {
    with_diesel_for(conn, |orm| {
        queries::latest_artifact(orm, image_id, keys, format_prefix)
    })
}

/// Latest stored artifact path emitted by a specific `plugin_id` for `image_id` via Diesel.
pub fn latest_artifact_for_plugin(
    conn: &Connection,
    image_id: &str,
    plugin_id: &str,
    artifact_key: &str,
    format_prefix: Option<&str>,
) -> Result<Option<String>, ResultStoreError> {
    with_diesel_for(conn, |orm| {
        queries::latest_artifact_for_plugin(orm, image_id, plugin_id, artifact_key, format_prefix)
    })
}

/// Deletes stored results for an image via Diesel.
pub fn delete_for_image(conn: &Connection, image_id: &str) -> Result<usize, ResultStoreError> {
    with_diesel_for(conn, |orm| queries::delete_for_image(orm, image_id))
}
