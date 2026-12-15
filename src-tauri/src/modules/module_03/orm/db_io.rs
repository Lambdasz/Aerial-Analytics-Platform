//! Tauri managed state ([`MapStore`]) for Diesel ORM SQLite connections in Module 03.
//!
//! Consistent with Module 1's `SessionStore` pattern, `MapStore` opens a `diesel::SqliteConnection`
//! to `aerial.db` **lazily** on first access, enables PRAGMA WAL + `busy_timeout` +
//! `foreign_keys`, and runs `migrate_map_schema` idempotently once — **100% pure
//! Diesel ORM (zero `rusqlite`, zero `static` global singleton, zero dependency on `AppState`)**.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diesel::connection::SimpleConnection;
use diesel::sqlite::SqliteConnection;
use diesel::Connection;

use super::migration_io::migrate_map_schema;
use crate::modules::module_03::error::MapControllerError;
use crate::plugin_manager::error::CommandError;

const ORM_PRAGMAS_SQL: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA busy_timeout = 5000;
    PRAGMA foreign_keys = ON;
";

/// Opens a new Diesel SQLite connection to `db_path` and enables PRAGMA WAL + FK.
fn open_orm_connection(db_path: &Path) -> Result<SqliteConnection, MapControllerError> {
    let url = db_path.to_str().ok_or_else(|| {
        MapControllerError::StorageError("SQLite database path is not valid UTF-8".to_string())
    })?;
    // Technical reason for `let mut`: Diesel `batch_execute` requires a mutable reference on the new connection.
    let mut conn = SqliteConnection::establish(url).map_err(|e| {
        MapControllerError::StorageError(format!(
            "Failed to open Diesel SQLite connection '{}': {e}",
            db_path.display()
        ))
    })?;
    conn.batch_execute(ORM_PRAGMAS_SQL).map_err(|e| {
        MapControllerError::StorageError(format!("Failed to apply SQLite PRAGMAs: {e}"))
    })?;
    Ok(conn)
}

/// Opens a Diesel SQLite connection and runs the Module 03 schema migration idempotently.
fn open_and_migrate(db_path: &Path) -> Result<SqliteConnection, MapControllerError> {
    // Technical reason for `let mut`: Diesel migrations require `&mut SqliteConnection`.
    let mut conn = open_orm_connection(db_path)?;
    migrate_map_schema(&mut conn)?;
    Ok(conn)
}

/// Tauri managed state for Module 03 SQLite database access via Diesel ORM (100% pure Diesel).
///
/// The connection is *lazy* (`Option<SqliteConnection>`): constructing [`MapStore::new`] does not
/// touch disk, and the connection is opened and migrated once on the first operation.
///
/// # Why `Arc<Mutex<...>>`?
/// - `diesel::SqliteConnection` is `Send` but **`!Sync`** (a single `libsqlite3` handle cannot
///   safely be accessed concurrently from multiple threads).
/// - Tauri managed state (`tauri::State<MapStore>`) and background Tokio workers require a
///   `Send + Sync` handle that can be shared across concurrent IPC commands.
/// - Every Diesel query requires exclusive mutable access (`&mut SqliteConnection`), so `Mutex`
///   enforces mutual exclusion (one thread at a time) while `Arc` allows cheap `Clone` sharing.
#[derive(Clone)]
pub struct MapStore {
    path: PathBuf,
    connection: Arc<Mutex<Option<SqliteConnection>>>,
}

impl MapStore {
    /// Lazily creates a `MapStore` instance for the `aerial.db` database path.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Arc::new(Mutex::new(None)),
        }
    }

    /// Wraps an already-open Diesel connection (for isolated testing only).
    #[cfg(test)]
    pub fn from_connection(conn: SqliteConnection) -> Self {
        Self {
            path: PathBuf::from(":memory:"),
            connection: Arc::new(Mutex::new(Some(conn))),
        }
    }

    /// Creates an isolated in-memory `MapStore` instance (full Module 1 + Module 3 schema)
    /// for parallel unit tests without global singleton conflicts.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        let conn = crate::modules::module_03::tests::open_in_memory_orm_db();
        Self::from_connection(conn)
    }

    /// Runs a Module 03 database operation returning the [`MapControllerError`] domain error.
    pub fn with_connection<T, F>(&self, operation: F) -> Result<T, MapControllerError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<T, MapControllerError>,
    {
        // Technical reason for `let mut`: MutexGuard requires mutable access for lazy initialization and Diesel queries.
        let mut guard = self.connection.lock().map_err(|e| {
            MapControllerError::StorageError(format!("Failed to lock MapStore: {e}"))
        })?;
        let conn = match &mut *guard {
            Some(existing) => existing,
            slot => slot.insert(open_and_migrate(&self.path)?),
        };
        operation(conn)
    }

    /// Runs a database operation for a Tauri IPC command with [`CommandError`] error mapping.
    pub fn with_db<T, E, F>(&self, operation: F) -> Result<T, CommandError>
    where
        E: Into<CommandError>,
        F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
    {
        // Technical reason for `let mut`: MutexGuard requires mutable access for lazy initialization and Diesel queries.
        let mut guard = self.connection.lock().map_err(|e| CommandError {
            code: "DATABASE_ERROR".to_string(),
            message: format!("Failed to lock MapStore: {e}"),
        })?;
        let conn = match &mut *guard {
            Some(existing) => existing,
            slot => slot.insert(open_and_migrate(&self.path).map_err(CommandError::from)?),
        };
        operation(conn).map_err(Into::into)
    }
}
