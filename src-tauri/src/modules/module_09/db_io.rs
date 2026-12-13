//! Diesel connection for Module 9 storage.
//!
//! Module 9's public functions keep taking the shared rusqlite connection
//! (`AppState.db`), which Modules 10 and 11 and the commands pass in. Diesel
//! cannot run on a rusqlite handle, so [`with_orm`] opens a Diesel
//! `SqliteConnection` on the same database file (`Connection::path`), the way
//! Module 1's `SessionStore` and Module 11's repository do, and keeps it for
//! the next call.
//!
//! An in-memory database has no file another connection could open, so it is
//! refused: tests use a temporary database file instead (`test_db`).
//!
//! Every Module 9 query runs inside one [`with_orm`] call; a query helper
//! never calls [`with_orm`] again (the connection lock is not reentrant).

use std::sync::{Mutex, OnceLock};

use diesel::connection::SimpleConnection;
use diesel::sqlite::SqliteConnection;
use diesel::Connection as _;
use rusqlite::Connection;

use super::plots::PlotError;

/// Connection settings: wait for a lock instead of failing at once while
/// another connection (rusqlite, Module 1 or Module 11) writes.
const ORM_PRAGMAS_SQL: &str = "PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;";

/// The Diesel connection of the last database file used, kept between calls.
static ORM_CONNECTION: OnceLock<Mutex<Option<(String, SqliteConnection)>>> = OnceLock::new();

/// Database file of a rusqlite connection; an in-memory or temporary
/// database (no path, or an empty one) has none. Pure.
pub fn database_path(path: Option<&str>) -> Result<&str, PlotError> {
    path.filter(|path| !path.is_empty()).ok_or_else(|| {
        PlotError(
            "Module 9 storage needs a database file; in-memory SQLite is not supported".into(),
        )
    })
}

/// Opens a Diesel connection to `path` with [`ORM_PRAGMAS_SQL`]. Impure.
fn open_orm_connection(path: &str) -> Result<SqliteConnection, PlotError> {
    SqliteConnection::establish(path)
        .map_err(PlotError::from)
        .and_then(|mut connection| {
            connection.batch_execute(ORM_PRAGMAS_SQL)?;
            Ok(connection)
        })
}

/// The cached connection when it belongs to `path`, otherwise a new one. Impure.
fn connection_for(
    cached: Option<(String, SqliteConnection)>,
    path: &str,
) -> Result<SqliteConnection, PlotError> {
    match cached.filter(|(cached_path, _)| cached_path == path) {
        Some((_, connection)) => Ok(connection),
        None => open_orm_connection(path),
    }
}

/// Runs `operation` on a Diesel connection to the database file of `conn`.
/// The connection is kept for the next call on the same file. Impure.
pub fn with_orm<T>(
    conn: &Connection,
    operation: impl FnOnce(&mut SqliteConnection) -> Result<T, PlotError>,
) -> Result<T, PlotError> {
    let path = database_path(conn.path())?;
    ORM_CONNECTION
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|error| PlotError(format!("Module 9 ORM connection lock poisoned: {error}")))
        .and_then(|mut slot| {
            connection_for(slot.take(), path).and_then(|mut connection| {
                let result = operation(&mut connection);
                *slot = Some((path.to_string(), connection));
                result
            })
        })
}

/// A rusqlite connection on a temporary database file, for Module 9 tests.
/// Derefs to the connection; the file is removed when it is dropped.
#[cfg(test)]
pub struct TestDb {
    // Declared before `_dir` so the connection closes before the folder goes.
    conn: Connection,
    _dir: tempfile::TempDir,
}

#[cfg(test)]
impl TestDb {
    /// The connection and the folder holding its file, for a test that moves
    /// the connection (e.g. into a `Mutex`); keep the folder alive as long.
    pub fn into_parts(self) -> (Connection, tempfile::TempDir) {
        (self.conn, self._dir)
    }
}

#[cfg(test)]
impl std::ops::Deref for TestDb {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

/// An empty temporary database file (see [`TestDb`]).
#[cfg(test)]
pub fn test_db() -> TestDb {
    let dir = tempfile::tempdir().expect("temporary folder");
    let conn = Connection::open(dir.path().join("module09-test.db")).expect("test database");
    TestDb { conn, _dir: dir }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_databases_have_no_path() {
        assert!(database_path(None).is_err());
        assert!(database_path(Some("")).is_err());
        assert_eq!(
            database_path(Some("/data/aerial.db")).unwrap(),
            "/data/aerial.db"
        );
    }

    #[test]
    fn in_memory_connection_is_refused() {
        let conn = Connection::open_in_memory().unwrap();
        let error = with_orm(&conn, |_| Ok(())).unwrap_err();
        assert!(error.0.contains("in-memory"), "{error}");
    }
}
