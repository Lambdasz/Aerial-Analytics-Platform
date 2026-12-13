//! Utilitas terpusat untuk eksekusi Tauri IPC command, serialisasi, dan deserialisasi Modul 03.
//!
//! Fungsi handler higher-order membungkus validasi instance primer, koneksi Diesel ORM via
//! managed state [`MapStore`], pemetaan error domain ke [`CommandError`], serta emisi event Tauri
//! tanpa ketergantungan pada `AppState` maupun mutabilitas lokal yang tidak diperlukan.

use diesel::sqlite::SqliteConnection;
use serde::{de::DeserializeOwned, Serialize};
use tauri::Emitter;

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::instance_lock;
use crate::plugin_manager::error::CommandError;

/// Menjalankan Tauri IPC command baca-saja/murni dan memetakan error domain ke `CommandError`.
pub fn handle_command<T, E, F>(action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce() -> Result<T, E>,
{
    action().map_err(Into::into)
}

/// Menjalankan Tauri IPC command mutasi dengan guard instance primer.
pub fn handle_write_command<T, E, F>(action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce() -> Result<T, E>,
{
    instance_lock::require_primary_instance()?;
    action().map_err(Into::into)
}

/// Menjalankan Tauri IPC command baca-saja menggunakan managed state Diesel ORM [`MapStore`].
pub fn handle_db_command<T, E, F>(store: &MapStore, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
{
    store.with_db(action)
}

/// Menjalankan Tauri IPC command tulis ke SQLite setelah memastikan proses berstatus instance primer.
pub fn handle_db_write_command<T, E, F>(store: &MapStore, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
{
    instance_lock::require_primary_instance()?;
    store.with_db(action)
}

/// Menjalankan Tauri IPC command tulis ke SQLite lalu memancarkan event ke frontend.
pub fn handle_db_write_and_emit<T, P, E, F, M>(
    app: &tauri::AppHandle,
    store: &MapStore,
    event_name: &str,
    action: F,
    event_payload: M,
) -> Result<T, CommandError>
where
    P: Serialize + Clone,
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
    M: FnOnce(&T) -> P,
{
    instance_lock::require_primary_instance()?;
    let result = store.with_db(action)?;
    let payload = event_payload(&result);
    let _ = app.emit(event_name, payload);
    Ok(result)
}

/// Menserialisasikan tipe Rust menjadi string JSON ringkas dengan pemetaan error terpusat.
pub fn serialize_json<T: Serialize>(value: &T) -> Result<String, MapControllerError> {
    serde_json::to_string(value).map_err(MapControllerError::from)
}

/// Mendeserialisasikan string JSON menjadi tipe target `T` dengan pemetaan error terpusat.
pub fn deserialize_json<T: DeserializeOwned>(raw: &str) -> Result<T, MapControllerError> {
    serde_json::from_str(raw).map_err(MapControllerError::from)
}

/// Menserialisasikan tipe Rust menjadi string JSON ringkas dengan nilai fallback jika gagal.
pub fn serialize_json_or_default<T: Serialize>(value: &T, fallback: &str) -> String {
    serialize_json(value).unwrap_or_else(|_| fallback.to_string())
}

/// Mendeserialisasikan string JSON menjadi tipe `T`, mengembalikan `T::default()` jika gagal.
pub fn deserialize_json_or_default<T: DeserializeOwned + Default>(raw: &str) -> T {
    deserialize_json(raw).unwrap_or_default()
}

/// Mendeserialisasikan string JSON opsional (mis. kolom SQLite nullable) menjadi `Option<T>`.
pub fn deserialize_json_optional<T: DeserializeOwned>(raw: Option<&str>) -> Option<T> {
    raw.and_then(|text| deserialize_json(text).ok())
}
