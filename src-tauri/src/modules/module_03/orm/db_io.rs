//! Managed state Tauri ([`MapStore`]) untuk koneksi Diesel ORM SQLite pada Modul 03.
//!
//! Seragam dengan pola `SessionStore` Modul 1, `MapStore` membuka koneksi `diesel::SqliteConnection`
//! ke `aerial.db` secara **lazy** pada akses pertama, mengaktifkan PRAGMA WAL + `busy_timeout` +
//! `foreign_keys`, dan menjalankan `migrate_map_schema` secara idempoten satu kali — **100% pure
//! Diesel ORM (0 `rusqlite`, 0 `static` global singleton, 0 ketergantungan pada `AppState`)**.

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

/// Membuka koneksi Diesel SQLite baru ke `db_path` dan mengaktifkan PRAGMA WAL + FK.
fn open_orm_connection(db_path: &Path) -> Result<SqliteConnection, MapControllerError> {
    let url = db_path.to_str().ok_or_else(|| {
        MapControllerError::StorageError("SQLite database path is not valid UTF-8".to_string())
    })?;
    // Alasan teknis `let mut`: Diesel `batch_execute` memerlukan referensi mutable pada koneksi baru.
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

/// Membuka koneksi Diesel SQLite dan menjalankan migrasi skema Modul 03 secara idempoten.
fn open_and_migrate(db_path: &Path) -> Result<SqliteConnection, MapControllerError> {
    // Alasan teknis `let mut`: migrasi Diesel memerlukan `&mut SqliteConnection`.
    let mut conn = open_orm_connection(db_path)?;
    migrate_map_schema(&mut conn)?;
    Ok(conn)
}

/// Tauri managed state untuk akses database SQLite Modul 03 via Diesel ORM (100% pure Diesel).
///
/// Koneksi bersifat *lazy* (`Option<SqliteConnection>`): konstruksi [`MapStore::new`] tidak
/// menyentuh disk, dan koneksi baru dibuka + dimigrasi sekali saat operasi pertama dijalankan.
/// `#[derive(Clone)]` membagikan handle `Arc<Mutex<_>>` yang sama ke background workers.
#[derive(Clone)]
pub struct MapStore {
    path: PathBuf,
    connection: Arc<Mutex<Option<SqliteConnection>>>,
}

impl MapStore {
    /// Membuat instance `MapStore` secara lazy untuk path database `aerial.db`.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Arc::new(Mutex::new(None)),
        }
    }

    /// Membungkus koneksi Diesel yang sudah terbuka (khusus pengujian terisolasi).
    #[cfg(test)]
    pub fn from_connection(conn: SqliteConnection) -> Self {
        Self {
            path: PathBuf::from(":memory:"),
            connection: Arc::new(Mutex::new(Some(conn))),
        }
    }

    /// Membuat instance `MapStore` in-memory terisolasi (skema Modul 1 + Modul 3 lengkap)
    /// untuk unit test paralel tanpa konflik global singleton.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        let conn = crate::modules::module_03::tests::open_in_memory_orm_db();
        Self::from_connection(conn)
    }

    /// Menjalankan operasi database Modul 03 dengan error domain [`MapControllerError`].
    pub fn with_connection<T, F>(&self, operation: F) -> Result<T, MapControllerError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<T, MapControllerError>,
    {
        // Alasan teknis `let mut`: MutexGuard perlu akses mutable untuk inisialisasi lazy & query Diesel.
        let mut guard = self.connection.lock().map_err(|e| {
            MapControllerError::StorageError(format!("Failed to lock MapStore: {e}"))
        })?;
        let conn = match &mut *guard {
            Some(existing) => existing,
            slot => slot.insert(open_and_migrate(&self.path)?),
        };
        operation(conn)
    }

    /// Menjalankan operasi database untuk Tauri IPC command dengan pemetaan error [`CommandError`].
    pub fn with_db<T, E, F>(&self, operation: F) -> Result<T, CommandError>
    where
        E: Into<CommandError>,
        F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
    {
        // Alasan teknis `let mut`: MutexGuard perlu akses mutable untuk inisialisasi lazy & query Diesel.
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
