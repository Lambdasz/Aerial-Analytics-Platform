use std::path::PathBuf;

use crate::plugin_manager::executor::ActiveJobTracker;
use crate::plugin_manager::models::{
    InputsSpec, PluginBundle, PluginExecutionConfig, PluginManifest, PluginMetadata, PluginRuntime,
};
use crate::plugin_manager::registry::PluginRegistry;

pub(super) fn test_app_state(
    registry: PluginRegistry,
    db_conn: rusqlite::Connection,
) -> crate::AppState {
    crate::AppState {
        plugins: std::sync::Arc::new(tokio::sync::RwLock::new(registry)),
        jobs: std::sync::Arc::new(tokio::sync::RwLock::new(ActiveJobTracker::new())),
        state_path: None,
        db: std::sync::Arc::new(std::sync::Mutex::new(db_conn)),
        library_root: std::sync::Arc::new(std::env::temp_dir()),
    }
}

pub(super) fn mock_plugin_bundle(
    id: &str,
    install_path: PathBuf,
    runtime_type: &str,
    entrypoint: &str,
    enabled: bool,
    timeout_seconds: u64,
) -> PluginBundle {
    PluginBundle {
        install_path,
        manifest: PluginManifest {
            schema: None,
            manifest_version: 1,
            metadata: PluginMetadata {
                id: id.to_string(),
                name: "Test Executor Plugin".to_string(),
                version: "1.0.0".to_string(),
                author: None,
                license: None,
                description: "Test plugin for executor".to_string(),
                category: None,
                tags: vec![],
                min_core_version: None,
            },
            runtime: PluginRuntime {
                runtime_type: runtime_type.to_string(),
                entrypoint: entrypoint.to_string(),
                min_python_version: None,
                dependencies_file: None,
                healthcheck_flag: None,
            },
            execution: Some(PluginExecutionConfig {
                timeout_seconds,
                provides_output_dir_arg: true,
                concurrency: "sequential".to_string(),
                gpu: None,
            }),
            assets: Vec::new(),
        },
        parameters_raw: serde_json::json!({}),
        inputs_spec: InputsSpec {
            granularity: "single_image".to_string(),
            supported_mime_types: vec!["image/jpeg".to_string()],
            requires_metadata: vec![],
            optional_metadata: vec![],
            supports_aoi: false,
            aoi_format: None,
        },
        inputs_raw: serde_json::json!({}),
        outputs_raw: serde_json::json!({}),
        enabled,
        source: "builtin".to_string(),
        health_status: "healthy".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}

pub(super) fn make_bundle(id: &str, enabled: bool, timeout_seconds: Option<u64>) -> PluginBundle {
    PluginBundle {
        install_path: PathBuf::from("/mock/test"),
        manifest: PluginManifest {
            schema: None,
            manifest_version: 1,
            metadata: PluginMetadata {
                id: id.to_string(),
                name: id.to_string(),
                version: "1.0.0".to_string(),
                author: None,
                license: None,
                description: "Desc".to_string(),
                category: None,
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
            execution: timeout_seconds.map(|t| PluginExecutionConfig {
                timeout_seconds: t,
                provides_output_dir_arg: true,
                concurrency: "sequential".to_string(),
                gpu: None,
            }),
            assets: Vec::new(),
        },
        inputs_spec: InputsSpec {
            granularity: "single_image".to_string(),
            supported_mime_types: vec!["image/jpeg".to_string()],
            requires_metadata: vec![],
            optional_metadata: vec![],
            supports_aoi: false,
            aoi_format: None,
        },
        inputs_raw: serde_json::json!({}),
        parameters_raw: serde_json::json!({}),
        outputs_raw: serde_json::json!({}),
        enabled,
        source: "builtin".to_string(),
        health_status: "unknown".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}
