//! Pure Core models, Diesel row mappings, error types, and artifact/metric selectors
//! for `plugin_image_result`.
//!
//! # Purity
//! Strictly pure types and deterministic projections — zero I/O, locking, or clock access.

use diesel::{Insertable, Queryable, Selectable};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use super::schema::plugin_image_result;

/// Domain error produced by [`super::ResultStore`] and Diesel `plugin_image_result` queries.
#[derive(Debug, Error)]
pub enum ResultStoreError {
    /// A database query failed.
    #[error("plugin result ORM query failed: {0}")]
    Orm(#[from] diesel::result::Error),

    /// The database could not be opened.
    #[error("failed to open plugin result database connection: {0}")]
    Connection(String),

    /// The database lock is poisoned.
    #[error("plugin result database lock poisoned: {0}")]
    LockPoisoned(String),

    /// The database path is not valid UTF-8.
    #[error("plugin result database path is not valid UTF-8: {0}")]
    InvalidPath(String),

    /// The store needs a file-backed database.
    #[error("plugin result compatibility shim requires a file-backed SQLite database; in-memory SQLite is not supported")]
    InMemoryUnsupported,
}

/// One stored plugin run for one image.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImagePluginResult {
    /// Result id.
    pub id: String,
    /// Id of the analysed image.
    pub image_id: String,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Id of the plugin run that produced the value.
    pub execution_id: Option<String>,
    /// Raw plugin metrics object.
    pub metrics: Value,
    /// Artifact name -> artifact object (`file_path`, `format`, `bounds?`).
    pub artifacts: Value,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

/// Stored artifact metadata projected from `plugin_image_result`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredArtifact {
    /// Path of the file.
    pub file_path: String,
    /// File format of the output.
    pub format: String,
}

/// Diesel query row for `plugin_image_result`.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = plugin_image_result)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(crate) struct StoredPluginImageResult {
    pub id: String,
    pub image_id: String,
    pub session_id: Option<String>,
    pub plugin_id: String,
    pub execution_id: Option<String>,
    pub metrics: String,
    pub artifacts: String,
    pub created_at: String,
}

impl StoredPluginImageResult {
    /// Decodes a stored SQLite row into [`ImagePluginResult`], falling back to empty
    /// JSON objects when stored `metrics` or `artifacts` text is malformed. Pure.
    pub(crate) fn into_result(self) -> ImagePluginResult {
        ImagePluginResult {
            id: self.id,
            image_id: self.image_id,
            session_id: self.session_id,
            plugin_id: self.plugin_id,
            execution_id: self.execution_id,
            metrics: parse_json_object(&self.metrics),
            artifacts: parse_json_object(&self.artifacts),
            created_at: self.created_at,
        }
    }
}

/// Diesel insert payload for `plugin_image_result`.
#[derive(Debug, Insertable)]
#[diesel(table_name = plugin_image_result)]
pub(crate) struct NewPluginImageResult<'a> {
    pub id: &'a str,
    pub image_id: &'a str,
    pub session_id: Option<&'a str>,
    pub plugin_id: &'a str,
    pub execution_id: Option<&'a str>,
    pub metrics: &'a str,
    pub artifacts: &'a str,
    pub created_at: &'a str,
}

/// Decodes a stored JSON column into a [`Value`], defaulting to `{}` on corrupt text. Pure.
pub(crate) fn parse_json_object(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::Object(Map::new()))
}

/// Extracts an artifact's non-empty `file_path` and `format` when `format_prefix` matches. Pure.
pub(crate) fn extract_artifact_ref(
    artifacts: &Value,
    key: &str,
    format_prefix: Option<&str>,
) -> Option<StoredArtifact> {
    let artifact = artifacts.get(key)?;
    let format = artifact
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if format_prefix.is_some_and(|prefix| !format.starts_with(prefix)) {
        return None;
    }
    let file_path = artifact
        .get("file_path")
        .and_then(Value::as_str)
        .filter(|path| !path.trim().is_empty())
        .map(str::to_string)?;
    Some(StoredArtifact { file_path, format })
}

/// Picks the first numeric metric matching `keys` in priority order across newest-first `results`. Pure.
pub(crate) fn select_latest_metric(
    results: &[ImagePluginResult],
    keys: &[&str],
) -> Option<(f64, String)> {
    keys.iter().find_map(|key| {
        results.iter().find_map(|result| {
            result
                .metrics
                .get(*key)
                .and_then(Value::as_f64)
                .map(|value| (value, result.plugin_id.clone()))
        })
    })
}

/// Picks the first artifact path matching `keys` and `format_prefix` across newest-first `results`. Pure.
pub(crate) fn select_latest_artifact(
    results: &[ImagePluginResult],
    keys: &[&str],
    format_prefix: &str,
) -> Option<String> {
    keys.iter().find_map(|key| {
        results.iter().find_map(|result| {
            extract_artifact_ref(&result.artifacts, key, Some(format_prefix))
                .map(|found| found.file_path)
        })
    })
}
