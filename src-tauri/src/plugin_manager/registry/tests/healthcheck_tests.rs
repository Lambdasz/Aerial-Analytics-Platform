use super::super::discovery_core::parse_healthcheck_value;
use super::super::execute_healthcheck;
use super::fixtures::mock_bundle;

#[test]
fn test_healthcheck_stdout_parses_json_and_yaml_via_serde_yaml() {
    let json_stdout = r#"{"status": "healthy", "python_version": "3.11"}"#;
    let yaml_stdout = "status: healthy\npython_version: \"3.11\"\n";

    let parsed_json = serde_yaml::from_str::<serde_json::Value>(json_stdout)
        .expect("JSON stdout must parse under serde_yaml");
    let parsed_yaml = serde_yaml::from_str::<serde_json::Value>(yaml_stdout)
        .expect("YAML stdout must parse under serde_yaml");

    assert_eq!(parsed_json["status"], "healthy");
    assert_eq!(parsed_json["python_version"], "3.11");
    assert_eq!(parsed_yaml["status"], "healthy");
    assert_eq!(parsed_yaml["python_version"], "3.11");

    assert_eq!(parse_healthcheck_value(json_stdout), Some(parsed_json));
    assert_eq!(parse_healthcheck_value(yaml_stdout), Some(parsed_yaml));
    assert_eq!(parse_healthcheck_value(""), None);
    assert_eq!(parse_healthcheck_value("Missing OpenCV dependency\n"), None);
}

#[tokio::test]
async fn test_execute_healthcheck_python_healthy() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys, json
if "--healthcheck" in sys.argv:
    print(json.dumps({"status": "healthy", "python_version": "3.10"}))
    sys.exit(0)
sys.exit(1)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-health");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "healthy");
    assert_eq!(status.plugin_id, "test-health");
    assert!(status.details.is_some());
    assert!(status.error.is_none());
}

#[tokio::test]
async fn test_execute_healthcheck_python_unhealthy() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys
if "--healthcheck" in sys.argv:
    sys.stderr.write("Missing OpenCV dependency\n")
    sys.exit(1)
sys.exit(1)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-unhealthy");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "unhealthy");
    assert!(status.error.is_some());
    assert!(status.error.unwrap().contains("Missing OpenCV"));
}

#[tokio::test]
async fn test_execute_healthcheck_missing_entrypoint() {
    let temp_dir = tempfile::tempdir().unwrap();
    let mut bundle = mock_bundle("test-missing-entry");
    bundle.install_path = temp_dir.path().to_path_buf();
    bundle.manifest.runtime.entrypoint = "nonexistent.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "unhealthy");
    assert!(status.error.is_some());
}

#[tokio::test]
async fn test_execute_healthcheck_parses_json_error_on_success_status() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys, json
if "--healthcheck" in sys.argv:
    print(json.dumps({"status": "unhealthy", "error": "Model weights missing"}))
    sys.exit(0)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-unhealthy-zero-exit");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "unhealthy");
    assert_eq!(status.error.as_deref(), Some("Model weights missing"));
}

#[tokio::test]
async fn test_execute_healthcheck_python_yaml_stdout() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys
if "--healthcheck" in sys.argv:
    print("status: healthy\npython_version: '3.11'")
    sys.exit(0)
sys.exit(1)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-yaml-health");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "healthy");
    assert_eq!(
        status
            .details
            .as_ref()
            .and_then(|d| d.get("python_version"))
            .and_then(|v| v.as_str()),
        Some("3.11")
    );
    assert!(status.error.is_none());
}

#[tokio::test]
async fn test_execute_healthcheck_python_yaml_stderr() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path();
    let script_path = plugin_dir.join("main.py");
    std::fs::write(
        &script_path,
        r#"
import sys
if "--healthcheck" in sys.argv:
    sys.stderr.write("status: unhealthy\nerror: Missing rasterio dependency\n")
    sys.exit(1)
sys.exit(1)
"#,
    )
    .unwrap();

    let mut bundle = mock_bundle("test-yaml-unhealthy");
    bundle.install_path = plugin_dir.to_path_buf();
    bundle.manifest.runtime.entrypoint = "main.py".to_string();

    let status = execute_healthcheck(&bundle).await;
    assert_eq!(status.status, "unhealthy");
    assert_eq!(status.error.as_deref(), Some("Missing rasterio dependency"));
    assert!(status.details.is_some());
}
