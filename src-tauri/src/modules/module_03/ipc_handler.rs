//! Utilitas terpusat untuk eksekusi Tauri IPC command, serialisasi, dan deserialisasi Modul 03.
//!
//! Fungsi handler higher-order membungkus validasi instance primer, koneksi SQLite terpusat,
//! pemetaan error domain ke `CommandError`, serta emisi event Tauri tanpa mutabilitas lokal
//! yang tidak diperlukan.
//!
//! Catatan fungsi bawaan Rust: memanfaatkan trait `core::convert::From`/`Into`, `FnOnce`, serta
//! `Result::map_err` untuk abstraksi handler IPC dan JSON lintas domain.

use rusqlite::Connection;
use serde::{de::DeserializeOwned, Serialize};
use tauri::Emitter;

use crate::modules::module_03::db_io;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::instance_lock;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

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

/// Menjalankan Tauri IPC command baca-saja menggunakan koneksi SQLite terpusat dari `AppState`.
pub fn handle_db_command<T, E, F>(state: &AppState, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&Connection) -> Result<T, E>,
{
    db_io::with_db_connection(state, action)
}

/// Menjalankan Tauri IPC command tulis ke SQLite setelah memastikan proses berstatus instance primer.
pub fn handle_db_write_command<T, E, F>(state: &AppState, action: F) -> Result<T, CommandError>
where
    E: Into<CommandError>,
    F: FnOnce(&Connection) -> Result<T, E>,
{
    instance_lock::require_primary_instance()?;
    db_io::with_db_connection(state, action)
}

/// Menjalankan Tauri IPC command tulis ke SQLite lalu memancarkan event ke frontend.
pub fn handle_db_write_and_emit<T, P, E, F, M>(
    app: &tauri::AppHandle,
    state: &AppState,
    event_name: &str,
    action: F,
    event_payload: M,
) -> Result<T, CommandError>
where
    P: Serialize + Clone,
    E: Into<CommandError>,
    F: FnOnce(&Connection) -> Result<T, E>,
    M: FnOnce(&T) -> P,
{
    instance_lock::require_primary_instance()?;
    let result = db_io::with_db_connection(state, action)?;
    let payload = event_payload(&result);
    let _ = app.emit(event_name, payload);
    Ok(result)
}

/// Menserialisasikan tipe Rust menjadi string JSON ringkas dengan pemetaan error terpusat.
pub fn serialize_json<T: Serialize>(value: &T) -> Result<String, MapControllerError> {
    serde_json::to_string(value).map_err(MapControllerError::from)
}

/// Menserialisasikan tipe Rust menjadi string JSON terformat rapi dengan pemetaan error terpusat.
pub fn serialize_json_pretty<T: Serialize>(value: &T) -> Result<String, MapControllerError> {
    serde_json::to_string_pretty(value).map_err(MapControllerError::from)
}

/// Mendeserialisasikan string JSON menjadi tipe target `T` dengan pemetaan error terpusat.
pub fn deserialize_json<T: DeserializeOwned>(raw: &str) -> Result<T, MapControllerError> {
    serde_json::from_str(raw).map_err(MapControllerError::from)
}

/// Mengonversi tipe Rust `Serialize` menjadi `serde_json::Value`.
pub fn to_json_value<T: Serialize>(value: &T) -> Result<serde_json::Value, MapControllerError> {
    serde_json::to_value(value).map_err(MapControllerError::from)
}

/// Mengonversi `serde_json::Value` menjadi tipe target `T` dengan pemetaan error terpusat.
pub fn from_json_value<T: DeserializeOwned>(
    value: serde_json::Value,
) -> Result<T, MapControllerError> {
    serde_json::from_value(value).map_err(MapControllerError::from)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActiveJobTracker, PluginRegistry};
    use serde::Deserialize;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use tokio::sync::RwLock;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct SamplePayload {
        id: String,
        value: i64,
    }

    #[test]
    fn handle_command_maps_ok_and_err() {
        let ok_res: Result<i32, CommandError> =
            handle_command(|| Ok::<i32, MapControllerError>(99));
        assert_eq!(ok_res.expect("ok result"), 99);

        let err_res: Result<i32, CommandError> = handle_command(|| {
            Err::<i32, MapControllerError>(MapControllerError::InvalidGeometry("invalid".into()))
        });
        let err = err_res.expect_err("expected mapped CommandError");
        assert_eq!(err.code, "INVALID_GEOMETRY");
    }

    #[test]
    fn handle_db_command_executes_sqlite_query() {
        let conn = Connection::open_in_memory().expect("in-memory db");
        let state = AppState {
            plugins: Arc::new(RwLock::new(PluginRegistry::new())),
            jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
            state_path: None,
            db: Arc::new(Mutex::new(conn)),
            library_root: Arc::new(PathBuf::from("/tmp")),
        };

        let val: i64 = handle_db_command(&state, |c| {
            c.query_row("SELECT 7 * 6", [], |r| r.get(0))
                .map_err(|e| MapControllerError::StorageError(e.to_string()))
        })
        .expect("query succeeds");
        assert_eq!(val, 42);
    }

    #[test]
    fn serialize_and_deserialize_json_round_trip() {
        let payload = SamplePayload {
            id: "aoi-01".to_string(),
            value: 123,
        };

        let compact = serialize_json(&payload).expect("compact serialize");
        let pretty = serialize_json_pretty(&payload).expect("pretty serialize");
        assert!(pretty.contains('\n'));

        let decoded_compact: SamplePayload = deserialize_json(&compact).expect("compact decode");
        let decoded_pretty: SamplePayload = deserialize_json(&pretty).expect("pretty decode");
        assert_eq!(decoded_compact, payload);
        assert_eq!(decoded_pretty, payload);

        let invalid: Result<SamplePayload, MapControllerError> = deserialize_json("{broken json");
        assert!(matches!(invalid, Err(MapControllerError::Serialization(_))));
    }

    #[test]
    fn json_value_conversion_round_trip() {
        let payload = SamplePayload {
            id: "layer-02".to_string(),
            value: 456,
        };

        let value = to_json_value(&payload).expect("to_json_value");
        assert_eq!(value["id"], "layer-02");
        assert_eq!(value["value"], 456);

        let restored: SamplePayload = from_json_value(value).expect("from_json_value");
        assert_eq!(restored, payload);
    }

    #[test]
    fn json_default_and_optional_helpers_handle_valid_and_invalid_input() {
        let mut map = serde_json::Map::new();
        map.insert(
            "source".to_string(),
            serde_json::Value::String("m03".into()),
        );

        let serialized = serialize_json_or_default(&map, "{}");
        assert_eq!(serialized, r#"{"source":"m03"}"#);

        let restored: serde_json::Map<String, serde_json::Value> =
            deserialize_json_or_default(&serialized);
        assert_eq!(restored, map);

        let fallback_map: serde_json::Map<String, serde_json::Value> =
            deserialize_json_or_default("{invalid json");
        assert!(fallback_map.is_empty());

        let parsed_opt: Option<Vec<String>> = deserialize_json_optional(Some(r#"["a","b"]"#));
        assert_eq!(parsed_opt, Some(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(deserialize_json_optional::<Vec<String>>(None), None);
        assert_eq!(deserialize_json_optional::<Vec<String>>(Some("{bad")), None);
    }
}
