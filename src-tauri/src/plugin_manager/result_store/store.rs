//! Tauri managed state ([`ResultStore`]) for Diesel ORM SQLite access in Module 2.
//!
//! Consistent with Module 1's `SessionStore` and Module 3's `MapStore`, `ResultStore`
//! opens a `diesel::SqliteConnection` to `aerial.db` lazily on first access, enables
//! `WAL` + `busy_timeout` + `foreign_keys`, and runs `migrate_result_schema` idempotently
//! once — 100% pure Diesel ORM with zero `rusqlite` and zero global singletons.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diesel::connection::SimpleConnection;
use diesel::sqlite::SqliteConnection;
use diesel::Connection;
use serde_json::Value;
use uuid::Uuid;

use super::library_read;
use super::models::{ImagePluginResult, ResultStoreError, StoredArtifact};
use super::queries;
use crate::models::Image;
use crate::modules::module_01::error::SessionError;

const ORM_PRAGMAS_SQL: &str = "
    PRAGMA busy_timeout = 5000;
    PRAGMA journal_mode = WAL;
    PRAGMA foreign_keys = ON;
";

/// Opens a new Diesel SQLite connection to `db_path` and applies standard PRAGMAs.
pub(super) fn open_orm_connection(db_path: &Path) -> Result<SqliteConnection, ResultStoreError> {
    let url = db_path
        .to_str()
        .ok_or_else(|| ResultStoreError::InvalidPath(db_path.display().to_string()))?;
    // Technical reason for `let mut`: Diesel `batch_execute` requires `&mut SqliteConnection`.
    let mut conn = SqliteConnection::establish(url)
        .map_err(|err| ResultStoreError::Connection(format!("'{}': {err}", db_path.display())))?;
    conn.batch_execute(ORM_PRAGMAS_SQL)?;
    Ok(conn)
}

/// Opens a Diesel SQLite connection and ensures `plugin_image_result` exists.
fn open_and_migrate(db_path: &Path) -> Result<SqliteConnection, ResultStoreError> {
    let mut conn = open_orm_connection(db_path)?;
    queries::migrate_result_schema(&mut conn)?;
    Ok(conn)
}

/// Tauri managed state for Module 2 persistence via Diesel ORM.
///
/// Constructing [`ResultStore::new`] does not touch disk; the connection opens
/// and migrates lazily on first use. Cloning shares the underlying `Arc<Mutex<_>>`
/// handle with background tasks and startup sweep threads.
#[derive(Clone)]
pub struct ResultStore {
    path: PathBuf,
    connection: Arc<Mutex<Option<SqliteConnection>>>,
}

impl ResultStore {
    /// Creates a lazy `ResultStore` targeting `path` (`aerial.db`).
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Arc::new(Mutex::new(None)),
        }
    }

    /// Wraps an already-open Diesel connection (isolated tests only).
    #[cfg(test)]
    pub fn from_connection(conn: SqliteConnection) -> Self {
        Self {
            path: PathBuf::from(":memory:"),
            connection: Arc::new(Mutex::new(Some(conn))),
        }
    }

    /// Creates an isolated in-memory Diesel `ResultStore` with `plugin_image_result` migrated.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        let mut conn =
            SqliteConnection::establish(":memory:").expect("in-memory Diesel SQLite connection");
        queries::migrate_result_schema(&mut conn).expect("migrate plugin_image_result schema");
        Self::from_connection(conn)
    }

    /// Creates an isolated in-memory Diesel `ResultStore` with both `plugin_image_result`
    /// and Module 1's `project`/`session`/`image` tables initialized for unit tests.
    #[cfg(test)]
    pub fn in_memory_with_library() -> Self {
        let mut conn =
            SqliteConnection::establish(":memory:").expect("in-memory Diesel SQLite connection");
        queries::migrate_result_schema(&mut conn).expect("migrate plugin_image_result schema");
        library_read::init_library_tables_for_test(&mut conn).expect("init test library tables");
        Self::from_connection(conn)
    }

    /// Runs `operation` against the lazily opened and migrated Diesel connection,
    /// mapping connection/lock errors into caller error type `E`.
    fn with_conn_as<T, E, F>(&self, operation: F) -> Result<T, E>
    where
        E: From<ResultStoreError>,
        F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
    {
        let mut guard = self
            .connection
            .lock()
            .map_err(|err| ResultStoreError::LockPoisoned(err.to_string()))?;
        let conn = match &mut *guard {
            Some(existing) => existing,
            slot => slot.insert(open_and_migrate(&self.path)?),
        };
        operation(conn)
    }

    /// Runs `operation` against the lazily opened and migrated Diesel connection.
    pub fn with_connection<T, F>(&self, operation: F) -> Result<T, ResultStoreError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<T, ResultStoreError>,
    {
        self.with_conn_as(operation)
    }

    /// Ensures the `plugin_image_result` table and index exist on disk.
    pub fn migrate(&self) -> Result<(), ResultStoreError> {
        self.with_connection(queries::migrate_result_schema)
    }

    /// Stores or refreshes the latest run of one plugin for one image.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_result(
        &self,
        image_id: &str,
        session_id: Option<&str>,
        plugin_id: &str,
        execution_id: Option<&str>,
        metrics: &Value,
        artifacts: &Value,
    ) -> Result<ImagePluginResult, ResultStoreError> {
        self.with_connection(|conn| {
            queries::upsert_result(
                conn,
                image_id,
                session_id,
                plugin_id,
                execution_id,
                metrics,
                artifacts,
            )
        })
    }

    /// Lists every stored result for one image, newest first.
    pub fn latest_for_image(
        &self,
        image_id: &str,
    ) -> Result<Vec<ImagePluginResult>, ResultStoreError> {
        self.with_connection(|conn| queries::latest_for_image(conn, image_id))
    }

    /// Latest stored numeric metric for one image across plugins by key priority.
    pub fn latest_metric(
        &self,
        image_id: &str,
        keys: &[&str],
    ) -> Result<Option<(f64, String)>, ResultStoreError> {
        self.with_connection(|conn| queries::latest_metric(conn, image_id, keys))
    }

    /// Latest artifact path for one image matching `keys` and `format_prefix`.
    pub fn latest_artifact(
        &self,
        image_id: &str,
        keys: &[&str],
        format_prefix: &str,
    ) -> Result<Option<String>, ResultStoreError> {
        self.with_connection(|conn| queries::latest_artifact(conn, image_id, keys, format_prefix))
    }

    /// Latest artifact path emitted by a specific `plugin_id` for `image_id`.
    pub fn latest_artifact_for_plugin(
        &self,
        image_id: &str,
        plugin_id: &str,
        artifact_key: &str,
        format_prefix: Option<&str>,
    ) -> Result<Option<String>, ResultStoreError> {
        self.with_connection(|conn| {
            queries::latest_artifact_for_plugin(
                conn,
                image_id,
                plugin_id,
                artifact_key,
                format_prefix,
            )
        })
    }

    /// Batch lookup of stored `artifact_key` descriptors emitted by `plugin_id` across `image_ids`.
    pub fn stored_artifacts_for_images(
        &self,
        image_ids: &[String],
        plugin_id: &str,
        artifact_key: &str,
        format_prefix: Option<&str>,
    ) -> Result<HashMap<String, StoredArtifact>, ResultStoreError> {
        self.with_connection(|conn| {
            queries::stored_artifacts_for_images(
                conn,
                image_ids,
                plugin_id,
                artifact_key,
                format_prefix,
            )
        })
    }

    /// Returns the `artifacts` JSON object of every stored plugin result.
    pub fn all_artifacts(&self) -> Result<Vec<Value>, ResultStoreError> {
        self.with_connection(queries::all_artifacts)
    }

    /// Deletes stored plugin results for an image.
    pub fn delete_for_image(&self, image_id: &str) -> Result<usize, ResultStoreError> {
        self.with_connection(|conn| queries::delete_for_image(conn, image_id))
    }

    /// Finds an imported image row by its stored library `file_path`.
    pub(crate) fn find_image_by_path(
        &self,
        file_path: &str,
    ) -> Result<Option<Image>, SessionError> {
        self.with_conn_as(|conn| library_read::find_image_by_path(conn, file_path))
    }

    /// Fetches a project's display name by `project_id`.
    pub(crate) fn get_project_name(&self, project_id: Uuid) -> Result<String, SessionError> {
        self.with_conn_as(|conn| library_read::get_project_name(conn, project_id))
    }

    /// Lists `(session_id, session_name)` pairs for a project in Module 1's capture-date order.
    pub(crate) fn list_project_sessions(
        &self,
        project_id: Uuid,
    ) -> Result<Vec<(Uuid, String)>, SessionError> {
        self.with_conn_as(|conn| library_read::list_project_sessions(conn, project_id))
    }

    /// Fetches `(session_id, session_name)` for a session by id.
    pub(crate) fn get_session_name(
        &self,
        session_id: Uuid,
    ) -> Result<(Uuid, String), SessionError> {
        self.with_conn_as(|conn| library_read::get_session_name(conn, session_id))
    }

    /// Lists every persisted image belonging to `session_id` ordered by `file_path`.
    pub(crate) fn get_images_by_session(
        &self,
        session_id: Uuid,
    ) -> Result<Vec<Image>, SessionError> {
        self.with_conn_as(|conn| library_read::get_images_by_session(conn, session_id))
    }

    /// Fetches a single persisted image by `image_id`.
    pub(crate) fn get_image(&self, image_id: Uuid) -> Result<Image, SessionError> {
        self.with_conn_as(|conn| library_read::get_image(conn, image_id))
    }
}
