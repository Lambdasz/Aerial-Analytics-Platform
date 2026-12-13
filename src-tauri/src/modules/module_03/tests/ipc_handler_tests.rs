//! Unit tests for IPC handler & JSON serialization utilities (`ipc_handler`).

use diesel::prelude::*;
use diesel::sql_types::BigInt;
use serde::{Deserialize, Serialize};

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler::{
    deserialize_json, deserialize_json_optional, deserialize_json_or_default, handle_command,
    handle_db_command, serialize_json, serialize_json_or_default,
};
use crate::plugin_manager::error::CommandError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SamplePayload {
    id: String,
    value: i64,
}

#[derive(QueryableByName)]
struct ScalarVal {
    #[diesel(sql_type = BigInt)]
    v: i64,
}

#[test]
fn handle_command_maps_ok_and_err() {
    let ok_res: Result<i32, CommandError> = handle_command(|| Ok::<i32, MapControllerError>(99));
    assert_eq!(ok_res.expect("ok result"), 99);

    let err_res: Result<i32, CommandError> = handle_command(|| {
        Err::<i32, MapControllerError>(MapControllerError::InvalidGeometry("invalid".into()))
    });
    let err = err_res.expect_err("expected mapped CommandError");
    assert_eq!(err.code, "INVALID_GEOMETRY");
}

#[test]
fn handle_db_command_executes_query_via_map_store() {
    let store = MapStore::in_memory();

    let val: i64 = handle_db_command(&store, |c| {
        let row: ScalarVal = diesel::sql_query("SELECT 7 * 6 AS v")
            .get_result(c)
            .map_err(MapControllerError::from)?;
        Ok::<i64, MapControllerError>(row.v)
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
    let decoded_compact: SamplePayload = deserialize_json(&compact).expect("compact decode");
    assert_eq!(decoded_compact, payload);

    let invalid: Result<SamplePayload, MapControllerError> = deserialize_json("{broken json");
    assert!(matches!(invalid, Err(MapControllerError::Serialization(_))));
}

#[test]
fn json_default_and_optional_helpers_handle_valid_and_invalid_input() {
    let map: serde_json::Map<String, serde_json::Value> = [(
        String::from("source"),
        serde_json::Value::String("m03".into()),
    )]
    .into_iter()
    .collect();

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
