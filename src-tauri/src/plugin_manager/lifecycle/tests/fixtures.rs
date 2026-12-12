use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use crate::plugin_manager::executor::{ActiveJobTracker, JobRecord, JobStatusDto};
use crate::plugin_manager::models::{
    InputsSpec, PluginBundle, PluginManifest, PluginMetadata, PluginRuntime, PluginStateStore,
};
use crate::plugin_manager::registry::PluginRegistry;

pub(super) fn empty_store() -> PluginStateStore {
    PluginStateStore {
        schema_version: 1,
        updated_at: "2026-11-01T00:00:00Z".to_string(),
        plugins: HashMap::new(),
    }
}

pub(super) fn make_manifest(id: &str, version: &str) -> PluginManifest {
    PluginManifest {
        schema: None,
        manifest_version: 1,
        metadata: PluginMetadata {
            id: id.to_string(),
            name: format!("Plugin {id}"),
            version: version.to_string(),
            author: None,
            license: None,
            description: format!("Test plugin {id}"),
            category: Some("vegetation".to_string()),
            tags: vec![],
            min_core_version: None,
        },
        runtime: PluginRuntime {
            runtime_type: "python".to_string(),
            entrypoint: "main.py".to_string(),
            min_python_version: None,
            dependencies_file: None,
            healthcheck_flag: None,
        },
        execution: None,
        assets: Vec::new(),
    }
}

pub(super) fn make_inputs_spec() -> InputsSpec {
    InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec!["image/jpeg".to_string()],
        requires_metadata: vec![],
        optional_metadata: vec![],
        supports_aoi: false,
        aoi_format: None,
    }
}

pub(super) fn mock_bundle(
    id: &str,
    source: &str,
    install_path: PathBuf,
    parameters_raw: serde_json::Value,
) -> PluginBundle {
    PluginBundle {
        install_path,
        manifest: make_manifest(id, "1.0.0"),
        inputs_spec: make_inputs_spec(),
        inputs_raw: serde_json::json!({}),
        parameters_raw,
        outputs_raw: serde_json::json!({}),
        enabled: true,
        source: source.to_string(),
        health_status: "unknown".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}

pub(super) fn make_bundle(id: &str, source: &str, install_path: PathBuf) -> PluginBundle {
    mock_bundle(id, source, install_path, serde_json::json!({}))
}

pub(super) fn test_app_state(
    state_path: Option<PathBuf>,
    library_root: PathBuf,
) -> crate::AppState {
    crate::AppState {
        plugins: std::sync::Arc::new(tokio::sync::RwLock::new(PluginRegistry::new())),
        jobs: std::sync::Arc::new(tokio::sync::RwLock::new(ActiveJobTracker::new())),
        state_path,
        db: std::sync::Arc::new(std::sync::Mutex::new(
            rusqlite::Connection::open_in_memory().unwrap(),
        )),
        library_root: std::sync::Arc::new(library_root),
    }
}

pub(super) fn create_test_app_state(temp_dir: &Path) -> crate::AppState {
    test_app_state(
        Some(temp_dir.join("plugin_state.yaml")),
        temp_dir.join("library"),
    )
}

pub(super) fn sample_parameters_schema() -> serde_json::Value {
    serde_json::json!({
        "parameters": [
            {
                "name": "threshold",
                "label": "Threshold",
                "type": "number",
                "default": 0.5,
                "min": 0.0,
                "max": 1.0
            },
            {
                "name": "mode",
                "label": "Mode",
                "type": "select",
                "options": ["FAST", "ACCURATE"],
                "default": "FAST"
            }
        ]
    })
}

pub(super) fn make_dummy_plugin_yaml(plugin_id: &str) -> String {
    format!(
        r#"manifest_version: 1
metadata:
  id: "{plugin_id}"
  name: "Test User Plugin"
  version: "1.0.0"
  description: "User test plugin"
  category: "vegetation"
  tags:
    - "user"
    - "test"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters:
  - name: "threshold"
    label: "Threshold"
    type: "number"
    default: 0.5
    min: 0.0
    max: 1.0
  - name: "mode"
    label: "Mode"
    type: "select"
    options:
      - "FAST"
      - "ACCURATE"
    default: "FAST"
inputs:
  granularity: "single_image"
  supported_mime_types:
    - "image/jpeg"
outputs:
  metrics: []
  artifacts: []
"#
    )
}

fn write_zip_file(zip_path: &Path, entries: &[(&str, &[u8])]) {
    let file = std::fs::File::create(zip_path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    for (name, bytes) in entries {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

pub(super) fn create_valid_zip_archive(zip_path: &Path, plugin_id: &str) {
    let plugin_yaml = make_dummy_plugin_yaml(plugin_id);
    write_zip_file(
        zip_path,
        &[
            ("plugin.yaml", plugin_yaml.as_bytes()),
            ("main.py", b"# entrypoint\nprint('hello')\n"),
        ],
    );
}

pub(super) fn create_valid_nested_zip_archive(zip_path: &Path, folder_name: &str, plugin_id: &str) {
    let plugin_yaml = make_dummy_plugin_yaml(plugin_id);
    let yaml_path = format!("{folder_name}/plugin.yaml");
    let entry_path = format!("{folder_name}/main.py");
    write_zip_file(
        zip_path,
        &[
            (&yaml_path, plugin_yaml.as_bytes()),
            (&entry_path, b"# entrypoint\nprint('hello')\n"),
        ],
    );
}

pub(super) fn create_legacy_json_zip_archive(zip_path: &Path, plugin_id: &str) {
    let manifest = format!(
        r#"{{
            "manifest_version": 1,
            "metadata": {{
                "id": "{plugin_id}",
                "name": "Legacy User Plugin",
                "version": "1.0.0",
                "description": "Legacy test plugin"
            }},
            "runtime": {{
                "type": "python",
                "entrypoint": "main.py"
            }},
            "parameters": "parameters.json",
            "inputs": "inputs.json",
            "outputs": "outputs.json"
        }}"#
    );
    let parameters = serde_json::to_string_pretty(&sample_parameters_schema()).unwrap();
    let inputs = r#"{"granularity": "single_image", "supported_mime_types": ["image/jpeg"]}"#;
    let outputs = r#"{"metrics": [], "artifacts": []}"#;
    write_zip_file(
        zip_path,
        &[
            ("manifest.json", manifest.as_bytes()),
            ("parameters.json", parameters.as_bytes()),
            ("inputs.json", inputs.as_bytes()),
            ("outputs.json", outputs.as_bytes()),
            ("main.py", b"# entrypoint\nprint('hello')\n"),
        ],
    );
}

pub(super) async fn insert_running_job(app_state: &crate::AppState, job_id: &str, plugin_id: &str) {
    let mut tracker = app_state.jobs.write().await;
    tracker.jobs.insert(
        job_id.to_string(),
        JobRecord {
            job_id: job_id.to_string(),
            plugin_id: plugin_id.to_string(),
            status: JobStatusDto::Running {
                progress_pct: 50,
                stage: "processing".to_string(),
            },
            result: None,
            started_at: "2026-10-25T12:00:00Z".to_string(),
            abort_handle: None,
            child_pid: None,
            output_dir: None,
        },
    );
}
