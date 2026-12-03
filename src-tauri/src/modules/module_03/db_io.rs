//! Utilitas terpusat untuk membuka dan mengelola koneksi SQLite pada Modul 03.
//!
//! Seluruh IPC command di Modul 03 memanggil `get_db_connection` atau
//! `with_db_connection` agar penguncian mutex dan pemetaan error `DATABASE_ERROR`
//! tidak diduplikasi pada masing-masing berkas command.
//!
//! Catatan fungsi bawaan Rust: koneksi SQLite global dikelola memakai primitif `std::sync::{Arc,
//! Mutex, MutexGuard, OnceLock}` serta combinator `Option::ok_or_else` dan `Result::map_err`.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use rusqlite::Connection;

use crate::modules::module_03::error::MapControllerError;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

static GLOBAL_DB: OnceLock<Arc<Mutex<Connection>>> = OnceLock::new();

/// Mendaftarkan handle koneksi SQLite global untuk worker latar belakang Modul 03.
pub fn init_global_db(db: Arc<Mutex<Connection>>) {
    let _ = GLOBAL_DB.set(db);
}

/// Menjalankan operasi database menggunakan handle koneksi SQLite global Modul 03.
pub fn with_global_db_connection<T, F>(operation: F) -> Result<T, MapControllerError>
where
    F: FnOnce(&Connection) -> Result<T, MapControllerError>,
{
    let db = GLOBAL_DB.get().ok_or_else(|| {
        MapControllerError::StorageError("Koneksi SQLite global belum diinisialisasi".to_string())
    })?;
    let conn = db
        .lock()
        .map_err(|e| MapControllerError::StorageError(format!("Gagal mengunci database: {e}")))?;
    operation(&conn)
}

/// Mengunci dan mengembalikan guard koneksi SQLite dari `AppState` dengan pemetaan error standar.
pub fn get_db_connection<'a>(
    state: &'a AppState,
) -> Result<MutexGuard<'a, Connection>, CommandError> {
    state.db.lock().map_err(|e| CommandError {
        code: "DATABASE_ERROR".to_string(),
        message: format!("Gagal mengakses database: {e}"),
    })
}

/// Menjalankan operasi database menggunakan koneksi SQLite terpusat dari `AppState`.
pub fn with_db_connection<T, E, F>(state: &AppState, operation: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&Connection) -> Result<T, E>,
{
    let conn = get_db_connection(state)?;
    operation(&conn).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::error::MapControllerError;
    use crate::{ActiveJobTracker, PluginRegistry};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use tokio::sync::RwLock;

    #[test]
    fn with_db_connection_executes_query() {
        let conn = Connection::open_in_memory().expect("in-memory db");
        let state = AppState {
            plugins: Arc::new(RwLock::new(PluginRegistry::new())),
            jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
            state_path: None,
            db: Arc::new(Mutex::new(conn)),
            library_root: Arc::new(PathBuf::from("/tmp")),
        };

        let val: i64 = with_db_connection(&state, |c| {
            c.query_row("SELECT 42", [], |r| r.get(0))
                .map_err(|e| MapControllerError::StorageError(e.to_string()))
        })
        .expect("query succeeds");
        assert_eq!(val, 42);
    }
}
