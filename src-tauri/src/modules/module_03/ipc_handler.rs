//! Centralized utilities for Module 03 Tauri IPC command execution, serialization, and deserialization.
//!
//! Higher-order handler functions wrap primary-instance validation, Diesel ORM connections via
//! managed state [`MapStore`], domain error mapping to [`CommandError`], and Tauri event emission
//! without depending on `AppState` or unnecessary local mutability.

use diesel::sqlite::SqliteConnection;
use serde::{de::DeserializeOwned, Serialize};
use tauri::Emitter;

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::instance_lock;
use crate::plugin_manager::error::CommandError;

/// Executes a read-only/pure Tauri IPC command and maps domain errors to `CommandError`.
pub fn handle_command<T, E, F>(action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce() -> Result<T, E>,
{
    action().map_err(Into::into)
}

/// Executes a mutating Tauri IPC command guarded by the primary-instance check.
pub fn handle_write_command<T, E, F>(action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce() -> Result<T, E>,
{
    instance_lock::require_primary_instance()?;
    action().map_err(Into::into)
}

/// Executes a read-only Tauri IPC command using the Diesel ORM managed state [`MapStore`].
pub fn handle_db_command<T, E, F>(store: &MapStore, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
{
    store.with_db(action)
}

/// Executes a SQLite write Tauri IPC command after ensuring the process is the primary instance.
pub fn handle_db_write_command<T, E, F>(store: &MapStore, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&mut SqliteConnection) -> Result<T, E>,
{
    instance_lock::require_primary_instance()?;
    store.with_db(action)
}

/// Executes a SQLite write Tauri IPC command and then emits an event to the frontend.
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

/// Serializes a Rust type into a compact JSON string with centralized error mapping.
pub fn serialize_json<T: Serialize>(value: &T) -> Result<String, MapControllerError> {
    serde_json::to_string(value).map_err(MapControllerError::from)
}

/// Deserializes a JSON string into target type `T` with centralized error mapping.
pub fn deserialize_json<T: DeserializeOwned>(raw: &str) -> Result<T, MapControllerError> {
    serde_json::from_str(raw).map_err(MapControllerError::from)
}

/// Serializes a Rust type into a compact JSON string, returning a fallback value on failure.
pub fn serialize_json_or_default<T: Serialize>(value: &T, fallback: &str) -> String {
    serialize_json(value).unwrap_or_else(|_| fallback.to_string())
}

/// Deserializes a JSON string into type `T`, returning `T::default()` on failure.
pub fn deserialize_json_or_default<T: DeserializeOwned + Default>(raw: &str) -> T {
    deserialize_json(raw).unwrap_or_default()
}

/// Deserializes an optional JSON string (e.g., from a nullable SQLite column) into `Option<T>`.
pub fn deserialize_json_optional<T: DeserializeOwned>(raw: Option<&str>) -> Option<T> {
    raw.and_then(|text| deserialize_json(text).ok())
}
