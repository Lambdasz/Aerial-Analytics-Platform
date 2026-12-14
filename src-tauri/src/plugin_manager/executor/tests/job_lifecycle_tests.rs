use std::collections::HashMap;

use super::fixtures::{mock_plugin_bundle, test_app_state};
use crate::plugin_manager::executor::{
    start_plugin_job_internal, JobStatusDto, StartJobRequestDto,
};
use crate::plugin_manager::registry::PluginRegistry;

#[tokio::test]
async fn test_start_plugin_job_gating_autofill_and_execution() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path().join("plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    let script = plugin_dir.join("main.py");
    std::fs::write(
        &script,
        r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
assert in_path.name == "payload.yaml", f"expected payload.yaml, got {in_path.name}"
assert out_path.name == "result.yaml", f"expected result.yaml, got {out_path.name}"
text = in_path.read_text()
exec_match = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE)
exec_id = exec_match.group(1) if exec_match else "unknown"
has_res = bool(re.search(r"resolution:\s*\n\s*-\s*2000\s*\n\s*-\s*1500", text))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    f"status: {'success' if has_res else 'failure'}\n"
    "execution_time_ms: 5\n"
    "metrics:\n"
    f"  autofilled: {'true' if has_res else 'false'}\n"
    "artifacts: {}\n"
    f"error: {'null' if has_res else 'Missing autofilled resolution'}\n"
)
"#,
    )
    .unwrap();

    let image_path = temp_dir.path().join("sample.jpg");
    std::fs::write(&image_path, b"jpg").unwrap();
    let image_str = image_path.to_string_lossy().into_owned();

    let db_path = temp_dir.path().join("library.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    crate::modules::module_01::flight_session::init_schema(&conn).unwrap();
    let project_id = uuid::Uuid::new_v4().to_string();
    let session_id = uuid::Uuid::new_v4().to_string();
    let image_id = uuid::Uuid::new_v4().to_string();
    let escaped_img = image_str.replace('\'', "''");
    conn.execute_batch(&format!(
        "INSERT INTO project (id, name, created_at, updated_at) VALUES ('{project_id}', 'Proj', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO session (id, project_id, name, created_at, updated_at) VALUES ('{session_id}', '{project_id}', 'Sess', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO image (id, session_id, file_path, width, height) VALUES ('{image_id}', '{session_id}', '{escaped_img}', 2000, 1500);"
    ))
    .unwrap();
    let store = crate::modules::module_01::orm::SessionStore::new(db_path);

    let mut registry = PluginRegistry::new();
    registry.register(mock_plugin_bundle(
        "enabled-plugin",
        plugin_dir.clone(),
        "python",
        "main.py",
        true,
        10,
    ));
    registry.register(mock_plugin_bundle(
        "disabled-plugin",
        plugin_dir,
        "python",
        "main.py",
        false,
        10,
    ));

    let state = test_app_state(registry, rusqlite::Connection::open_in_memory().unwrap());

    let missing_err = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "unknown".to_string(),
            session_id: None,
            target_image_path: image_str.clone(),
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: None,
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap_err();
    assert_eq!(missing_err.code, "PLUGIN_UNAVAILABLE");

    let disabled_err = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "disabled-plugin".to_string(),
            session_id: None,
            target_image_path: image_str.clone(),
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: None,
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap_err();
    assert_eq!(disabled_err.code, "PLUGIN_UNAVAILABLE");

    let missing_img_err = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "enabled-plugin".to_string(),
            session_id: None,
            target_image_path: temp_dir
                .path()
                .join("missing.jpg")
                .to_string_lossy()
                .into_owned(),
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: None,
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap_err();
    assert_eq!(missing_img_err.code, "IMAGE_NOT_FOUND");

    let handle = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "enabled-plugin".to_string(),
            session_id: Some("s1".to_string()),
            target_image_path: image_str,
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: None,
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(handle.status, "running");

    let mut completed_result = None;
    let mut output_dir_to_clean = None;
    for _ in 0..50 {
        {
            let guard = state.jobs.read().await;
            let rec = &guard.jobs[&handle.job_id];
            output_dir_to_clean = rec.output_dir.clone();
            if matches!(rec.status, JobStatusDto::Completed { .. }) {
                completed_result = rec.result.clone();
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    if let Some(dir) = output_dir_to_clean {
        let _ = std::fs::remove_dir_all(dir);
    }

    let dto = completed_result.expect("job should reach Completed");
    assert_eq!(dto.status, "success");
    assert_eq!(
        dto.metrics.get("autofilled"),
        Some(&serde_json::json!(true))
    );
}
