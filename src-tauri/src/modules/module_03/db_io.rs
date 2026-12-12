//! Utilitas terpusat untuk membuka dan mengelola koneksi Diesel ORM SQLite pada Modul 03.
//!
//! Seluruh IPC command dan worker latar belakang Modul 03 mengakses database melalui
//! `with_db_connection` atau `with_global_db_connection` menggunakan satu koneksi
//! `diesel::SqliteConnection` bersama yang mengarah ke `aerial.db` dengan mode WAL.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use crate::modules::module_03::error::MapControllerError;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

static GLOBAL_ORM_DB: OnceLock<Arc<Mutex<SqliteConnection>>> = OnceLock::new();

const ORM_PRAGMAS_SQL: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA busy_timeout = 5000;
    PRAGMA foreign_keys = ON;
";

/// Membuka koneksi Diesel SQLite baru ke `db_path` dan mengaktifkan PRAGMA WAL + FK.
pub fn open_orm_connection(db_path: &Path) -> Result<SqliteConnection, MapControllerError> {
    let url = db_path.to_str().ok_or_else(|| {
        MapControllerError::StorageError("Path database SQLite bukan UTF-8 valid".to_string())
    })?;
    let mut conn = SqliteConnection::establish(url).map_err(|e| {
        MapControllerError::StorageError(format!(
            "Gagal membuka koneksi Diesel SQLite '{}': {e}",
            db_path.display()
        ))
    })?;
    conn.batch_execute(ORM_PRAGMAS_SQL).map_err(|e| {
        MapControllerError::StorageError(format!("Gagal menerapkan PRAGMA SQLite: {e}"))
    })?;
    Ok(conn)
}

/// Menginisialisasi handle koneksi Diesel SQLite global Modul 03 pada `db_path`.
pub fn init_orm_db(db_path: &Path) -> Result<Arc<Mutex<SqliteConnection>>, MapControllerError> {
    if let Some(existing) = GLOBAL_ORM_DB.get() {
        return Ok(Arc::clone(existing));
    }
    let conn = open_orm_connection(db_path)?;
    let shared = Arc::new(Mutex::new(conn));
    let _ = GLOBAL_ORM_DB.set(Arc::clone(&shared));
    Ok(GLOBAL_ORM_DB.get().map(Arc::clone).unwrap_or(shared))
}

/// Mengunci koneksi Diesel SQLite global Modul 03 dengan pemetaan error standar.
pub fn get_db_connection(
    _state: &AppState,
) -> Result<MutexGuard<'static, SqliteConnection>, CommandError> {
    let db = GLOBAL_ORM_DB.get().ok_or_else(|| CommandError {
        code: "DATABASE_ERROR".to_string(),
        message: "Koneksi Diesel ORM Modul 03 belum diinisialisasi".to_string(),
    })?;
    db.lock().map_err(|e| CommandError {
        code: "DATABASE_ERROR".to_string(),
        message: format!("Gagal mengakses database ORM: {e}"),
    })
}

/// Menjalankan operasi database menggunakan koneksi Diesel SQLite global Modul 03.
pub fn with_global_db_connection<T, F>(operation: F) -> Result<T, MapControllerError>
where
    F: FnOnce(&mut SqliteConnection) -> Result<T, MapControllerError>,
{
    let db = GLOBAL_ORM_DB.get().ok_or_else(|| {
        MapControllerError::StorageError(
            "Koneksi Diesel ORM global belum diinisialisasi".to_string(),
        )
    })?;
    let mut conn = db
        .lock()
        .map_err(|e| MapControllerError::StorageError(format!("Gagal mengunci database: {e}")))?;
    operation(&mut conn)
}

/// Menjalankan operasi database untuk Tauri IPC command dengan pemetaan error `CommandError`.
pub fn with_db_connection<T, E, F>(state: &AppState, operation: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
{
    let mut conn = get_db_connection(state)?;
    operation(&mut conn).map_err(Into::into)
}
