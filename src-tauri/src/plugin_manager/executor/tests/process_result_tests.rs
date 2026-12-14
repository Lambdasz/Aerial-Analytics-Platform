use std::path::PathBuf;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::job_control::generate_job_id;
use crate::plugin_manager::executor::process_runner::{build_plugin_command, resolve_executable};
use crate::plugin_manager::executor::supervisor::read_and_validate_result;
use crate::plugin_manager::executor::target_lookup::autofill_image_metadata;

#[test]
fn test_generate_job_id_format() {
    let id = generate_job_id();
    assert!(id.starts_with("exec_"), "job_id must start with 'exec_'");
    let parts: Vec<&str> = id.splitn(3, '_').collect();
    assert_eq!(parts.len(), 3, "job_id must have 3 segments");
    assert_eq!(parts[1].len(), 8, "date segment must be 8 digits");
}

#[test]
fn test_read_and_validate_result_valid() {
    let temp_dir = tempfile::tempdir().unwrap();
    let out_dir = temp_dir.path();
    let artifact_file = out_dir.join("mask.png");
    std::fs::write(&artifact_file, b"fake png data").unwrap();

    let result_yaml = r#"execution_id: exec_test
status: success
execution_time_ms: 150
metrics:
  coverage_pct: 72.5
artifacts:
  mask:
    file_path: mask.png
    format: image/png
    bounds: [116.85, -1.24, 116.86, -1.23]
error: null
"#;

    let result_path = out_dir.join("result.yaml");
    std::fs::write(&result_path, result_yaml).unwrap();

    let parsed = read_and_validate_result(&result_path, out_dir).unwrap();
    assert_eq!(parsed.job_id, "exec_test");
    assert_eq!(parsed.status, "success");
    assert_eq!(parsed.execution_time_ms, 150);
    assert!(parsed.artifacts.contains_key("mask"));
}

#[test]
fn test_read_and_validate_result_missing_artifact() {
    let temp_dir = tempfile::tempdir().unwrap();
    let out_dir = temp_dir.path();

    let result_yaml = r#"execution_id: exec_test
status: success
execution_time_ms: 150
metrics: {}
artifacts:
  mask:
    file_path: non_existent.png
    format: image/png
"#;

    let result_path = out_dir.join("result.yaml");
    std::fs::write(&result_path, result_yaml).unwrap();

    let err = read_and_validate_result(&result_path, out_dir);
    assert!(err.is_err());
    assert_eq!(err.unwrap_err().code(), "ARTIFACT_MISSING");
}

#[test]
fn test_read_and_validate_result_sandbox_escape() {
    let temp_dir = tempfile::tempdir().unwrap();
    let out_dir = temp_dir.path().join("sandbox");
    std::fs::create_dir_all(&out_dir).unwrap();

    // Create an artifact file outside the sandbox (absolute and relative ../escape.png)
    let outside_dir = tempfile::tempdir().unwrap();
    let outside_file = outside_dir.path().join("evil.txt");
    std::fs::write(&outside_file, b"escaped!").unwrap();

    let result_yaml_abs = format!(
        "execution_id: exec_test\nstatus: success\nexecution_time_ms: 150\nmetrics: {{}}\nartifacts:\n  evil:\n    file_path: {}\n    format: text/plain\n",
        outside_file.to_string_lossy()
    );

    let result_path = out_dir.join("result.yaml");
    std::fs::write(&result_path, result_yaml_abs).unwrap();

    let err = read_and_validate_result(&result_path, &out_dir);
    assert!(err.is_err());
    assert_eq!(err.unwrap_err().code(), "SECURITY_VIOLATION");

    let relative_escape_file = temp_dir.path().join("escape.png");
    std::fs::write(&relative_escape_file, b"escaped png").unwrap();
    let result_yaml_rel = r#"execution_id: exec_test
status: success
execution_time_ms: 150
metrics: {}
artifacts:
  evil_rel:
    file_path: ../escape.png
    format: image/png
"#;
    std::fs::write(&result_path, result_yaml_rel).unwrap();

    let rel_err = read_and_validate_result(&result_path, &out_dir);
    assert!(rel_err.is_err());
    assert_eq!(rel_err.unwrap_err().code(), "SECURITY_VIOLATION");
}

#[test]
fn test_build_plugin_command_python_and_unsupported_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("main.py");
    std::fs::write(&script, "print('ok')\n").unwrap();

    let cmd = build_plugin_command(
        dir.path(),
        "main.py",
        "python",
        &[std::ffi::OsStr::new("--healthcheck")],
    );
    assert!(cmd.is_ok());

    let missing = build_plugin_command(
        dir.path(),
        "missing.py",
        "python",
        &[std::ffi::OsStr::new("--healthcheck")],
    );
    assert!(matches!(missing, Err(PluginError::SpawnFailed(_))));

    let unsupported = build_plugin_command(dir.path(), "main.wasm", "wasm", &[]);
    assert!(matches!(unsupported, Err(PluginError::SpawnFailed(_))));
}

#[test]
fn test_resolve_executable_python_binary_missing_and_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("main.py");
    std::fs::write(&script, "print('ok')\n").unwrap();

    let bin_name = if cfg!(target_os = "windows") {
        "worker.exe"
    } else {
        "worker"
    };
    let bin_path = dir.path().join(bin_name);
    std::fs::write(&bin_path, b"stub").unwrap();

    let payload_path = dir.path().join("payload.yaml");
    let result_path = dir.path().join("result.yaml");

    let py_cmd =
        resolve_executable(dir.path(), "main.py", "python", &payload_path, &result_path).unwrap();
    let py_args: Vec<String> = py_cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(py_args.contains(&"--input".to_string()));
    assert!(py_args.contains(&"--output".to_string()));
    assert!(py_args.contains(&payload_path.to_string_lossy().into_owned()));
    assert!(py_args.contains(&result_path.to_string_lossy().into_owned()));

    let bin_cmd =
        resolve_executable(dir.path(), "worker", "binary", &payload_path, &result_path).unwrap();
    assert_eq!(
        PathBuf::from(bin_cmd.as_std().get_program()),
        std::path::absolute(&bin_path).unwrap_or_else(|_| bin_path.clone())
    );

    let missing = resolve_executable(
        dir.path(),
        "absent.py",
        "python",
        &payload_path,
        &result_path,
    );
    assert!(matches!(missing, Err(PluginError::SpawnFailed(_))));

    let unsupported =
        resolve_executable(dir.path(), "main.py", "ruby", &payload_path, &result_path);
    assert!(matches!(unsupported, Err(PluginError::SpawnFailed(_))));
}

#[test]
fn autofill_image_metadata_returns_none_when_image_table_missing() {
    let dir = tempfile::tempdir().unwrap();
    let store = crate::modules::module_01::orm::SessionStore::new(dir.path().join("absent.db"));
    assert_eq!(autofill_image_metadata(&store, "/lib/any.jpg"), None);
}

#[test]
fn test_autofill_image_metadata_from_sqlite_fixture() {
    use crate::modules::module_01::flight_session::{
        image_from_metadata, init_schema, insert_image,
    };
    use crate::modules::module_01::orm::SessionStore;

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    init_schema(&conn).unwrap();

    let store = SessionStore::new(db_path);
    let project = store.create_project("Proj".into(), None).unwrap();
    let flight = store
        .create_session(project.id, Some("Sess".into()))
        .unwrap();

    let mut full_img = image_from_metadata(
        uuid::Uuid::new_v4(),
        flight.id,
        "/lib/full.jpg".into(),
        &Default::default(),
    );
    full_img.location_lat = Some(-1.25);
    full_img.location_lon = Some(116.85);
    full_img.captured_at = Some("2026-05-01T08:30:00".parse().unwrap());
    full_img.gps_altitude_m = Some(82.5);
    full_img.width = Some(4000);
    full_img.height = Some(3000);
    insert_image(&conn, &full_img).unwrap();

    let sparse_img = image_from_metadata(
        uuid::Uuid::new_v4(),
        flight.id,
        "/lib/sparse.jpg".into(),
        &Default::default(),
    );
    insert_image(&conn, &sparse_img).unwrap();

    assert_eq!(autofill_image_metadata(&store, "/lib/missing.jpg"), None);
    assert_eq!(autofill_image_metadata(&store, "/lib/sparse.jpg"), None);

    let full = autofill_image_metadata(&store, "/lib/full.jpg").expect("metadata expected");
    assert_eq!(full["resolution"], serde_json::json!([4000, 3000]));
    assert_eq!(
        full["gps"],
        serde_json::json!({ "lat": -1.25, "lon": 116.85 })
    );
    assert_eq!(full["altitude"], serde_json::json!(82.5));
    // Sea-level GPS altitude is never passed off as height above ground.
    assert!(full.get("relative_altitude").is_none());
    assert!(full.get("gsd_m").is_none());
    assert_eq!(full["timestamp"], serde_json::json!("2026-05-01 08:30:00"));

    conn.execute(
        "UPDATE image SET relative_altitude_m = ?1, focal_length_35mm = ?2, \
         gsd_m = ?3, gsd_source = ?4 WHERE id = ?5",
        rusqlite::params![
            80.0_f64,
            24_i64,
            0.03_f64,
            "focal_35mm",
            full_img.id.to_string()
        ],
    )
    .unwrap();
    let full = autofill_image_metadata(&store, "/lib/full.jpg").expect("metadata expected");
    assert_eq!(full["relative_altitude"], serde_json::json!(80.0));
    assert_eq!(full["focal_length_35mm"], serde_json::json!(24));
    assert_eq!(full["gsd_m"], serde_json::json!(0.03));
    assert_eq!(full["gsd_source"], serde_json::json!("focal_35mm"));
    // Module 1's footprint travels with the payload: 4000 × 0.03 m by 3000 × 0.03 m.
    let bounds: [f64; 4] = serde_json::from_value(full["bounds"].clone()).unwrap();
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    assert!((width_m - 120.0).abs() < 1e-6 && (height_m - 90.0).abs() < 1e-6);
    assert!(bounds[0] < 116.85 && bounds[2] > 116.85);
}
