use std::path::PathBuf;

use crate::plugin_manager::models::{
    InputsSpec, PluginBundle, PluginExecutionConfig, PluginManifest, PluginMetadata, PluginRuntime,
    TargetDescriptorDto,
};
use crate::plugin_manager::registry::PluginRegistry;

pub(super) fn default_inputs_spec() -> InputsSpec {
    InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec!["image/jpeg".to_string(), "image/tiff".to_string()],
        requires_metadata: Vec::new(),
        optional_metadata: Vec::new(),
        supports_aoi: true,
        aoi_format: None,
    }
}

pub(super) fn default_target_descriptor() -> TargetDescriptorDto {
    TargetDescriptorDto {
        granularity: "single_image".to_string(),
        mime_type: "image/jpeg".to_string(),
        has_gps: true,
        has_altitude: true,
        has_aoi: false,
        has_resolution: true,
    }
}

pub(super) fn test_app_state(
    registry: PluginRegistry,
    state_path: Option<PathBuf>,
    library_root: PathBuf,
) -> crate::AppState {
    crate::AppState {
        plugins: std::sync::Arc::new(tokio::sync::RwLock::new(registry)),
        jobs: std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::plugin_manager::executor::ActiveJobTracker::new(),
        )),
        state_path,
        db: std::sync::Arc::new(std::sync::Mutex::new(
            rusqlite::Connection::open_in_memory().unwrap(),
        )),
        library_root: std::sync::Arc::new(library_root),
    }
}

pub(super) fn mock_bundle(id: &str) -> PluginBundle {
    PluginBundle {
        install_path: PathBuf::from("/mock/plugins").join(id),
        manifest: PluginManifest {
            schema: None,
            manifest_version: 1,
            metadata: PluginMetadata {
                id: id.to_string(),
                name: format!("Plugin {}", id),
                version: "1.0.0".to_string(),
                author: Some("Author".to_string()),
                license: Some("MIT".to_string()),
                description: "Description".to_string(),
                category: Some("Vegetation".to_string()),
                tags: vec!["vegetation".to_string()],
                min_core_version: None,
            },
            runtime: PluginRuntime {
                runtime_type: "python".to_string(),
                entrypoint: "main.py".to_string(),
                min_python_version: None,
                dependencies_file: None,
                healthcheck_flag: None,
            },
            execution: Some(PluginExecutionConfig {
                timeout_seconds: 60,
                provides_output_dir_arg: true,
                concurrency: "sequential".to_string(),
                gpu: None,
            }),
            assets: Vec::new(),
        },
        inputs_spec: default_inputs_spec(),
        inputs_raw: serde_json::json!({
            "granularity": "single_image",
            "supported_mime_types": ["image/jpeg", "image/tiff"],
            "supports_aoi": true
        }),
        parameters_raw: serde_json::json!({}),
        outputs_raw: serde_json::json!({}),
        enabled: true,
        source: "builtin".to_string(),
        health_status: "healthy".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}

pub(super) fn valid_plugin_yaml(
    id: &str,
    version: &str,
    runtime_type: &str,
    entrypoint: &str,
    granularity: &str,
    mime_type: &str,
) -> String {
    format!(
        r#"manifest_version: 1
metadata:
  id: "{id}"
  name: "Plugin {id}"
  version: "{version}"
  description: "Test plugin {id}"
runtime:
  type: "{runtime_type}"
  entrypoint: "{entrypoint}"
parameters: []
inputs:
  granularity: "{granularity}"
  supported_mime_types:
    - "{mime_type}"
outputs:
  metrics: []
  artifacts: []
"#
    )
}
