//! Imperative shell for plugin pre-flight healthcheck execution and state persistence.

use super::super::error::PluginError;
use super::super::models::{HealthStatusDto, PluginBundle, PluginSource};
use super::discovery_core::{
    parse_healthcheck_value, with_healthcheck_state, HealthcheckStateInput,
};

/// Internal helper for running health checks against a plugin entrypoint and updating in-memory
/// and persisted plugin state.
///
/// # Purity
/// Imperative shell: reads bundle snapshot under lock, runs async [`execute_healthcheck`]
/// subprocess (no `rayon`), reads `chrono::Utc::now()`, delegates pure state transition to
/// [`with_healthcheck_state`], persists `plugin_state.yaml`, and updates `app_state.plugins`
/// under a short write lock.
pub(crate) async fn check_plugin_health_internal(
    plugin_id: &str,
    app_state: &crate::AppState,
) -> Result<HealthStatusDto, PluginError> {
    let bundle = {
        let registry = app_state.plugins.read().await;
        registry
            .plugins
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?
    };

    let result = execute_healthcheck(&bundle).await;

    // Re-read current `enabled` flag after the healthcheck subprocess completes
    // so a brand-new state record never writes a stale pre-toggle value.
    let current_enabled = {
        let registry = app_state.plugins.read().await;
        registry
            .plugins
            .get(plugin_id)
            .map(|b| b.enabled)
            .unwrap_or(bundle.enabled)
    };

    // Persist healthcheck status to plugin_state.yaml on blocking pool if state_path is configured or default exists
    let configured_state_path = app_state.state_path.clone();
    let plugin_id_owned = plugin_id.to_string();
    let bundle_version = bundle.manifest.metadata.version.clone();
    let bundle_source = bundle.source.clone();
    let result_status = result.status.clone();
    let result_error = result.error.clone();
    let now_iso = chrono::Utc::now().to_rfc3339();

    let _ = tokio::task::spawn_blocking(move || {
        crate::plugin_manager::lifecycle::with_state_file_lock(|| {
            let state_path_opt = configured_state_path.or_else(|| {
                let candidate = crate::plugin_manager::lifecycle::default_state_path();
                if candidate.exists() {
                    Some(candidate)
                } else {
                    None
                }
            });

            if let Some(state_path) = state_path_opt {
                let store = crate::plugin_manager::lifecycle::load_plugin_state(&state_path)
                    .unwrap_or_default();
                let source = PluginSource::from_label(&bundle_source);
                let next_store = with_healthcheck_state(
                    &store,
                    &HealthcheckStateInput {
                        plugin_id: &plugin_id_owned,
                        bundle_version: &bundle_version,
                        source,
                        enabled: current_enabled,
                        status: &result_status,
                        error_msg: result_error.as_deref(),
                        now_iso: &now_iso,
                    },
                );
                let _ =
                    crate::plugin_manager::lifecycle::save_plugin_state(&state_path, &next_store);
            }
        });
    })
    .await;

    // Update in-memory health status under short write lock
    {
        let mut registry = app_state.plugins.write().await;
        if let Some(b) = registry.plugins.get_mut(plugin_id) {
            b.health_status = result.status.clone();
        }
    }

    Ok(result)
}

/// Executes the pre-flight entrypoint health check subprocess (`<entrypoint> --healthcheck`) with a 10s timeout.
///
/// # Purity
/// Impure async process I/O: probes filesystem paths via `tokio::task::spawn_blocking`,
/// spawns child subprocesses, reads stdout/stderr pipes, and enforces a Tokio timeout.
pub(crate) async fn execute_healthcheck(bundle: &PluginBundle) -> HealthStatusDto {
    let plugin_id = bundle.manifest.metadata.id.clone();
    let version = bundle.manifest.metadata.version.clone();
    let install_path = bundle.install_path.clone();
    let entrypoint = bundle.manifest.runtime.entrypoint.clone();
    let runtime_type = bundle.manifest.runtime.runtime_type.clone();
    let healthcheck_flag = bundle
        .manifest
        .runtime
        .healthcheck_flag
        .as_deref()
        .unwrap_or("--healthcheck")
        .to_string();

    let cmd_res = tokio::task::spawn_blocking(move || {
        crate::plugin_manager::executor::build_plugin_command(
            &install_path,
            &entrypoint,
            &runtime_type,
            &[std::ffi::OsStr::new(&healthcheck_flag)],
        )
    })
    .await;

    let mut cmd = match cmd_res {
        Ok(Ok(mut c)) => {
            crate::plugin_manager::assets::apply_assets_env(&mut c, &plugin_id);
            c
        }
        Ok(Err(err)) => {
            return HealthStatusDto {
                status: "unhealthy".to_string(),
                plugin_id,
                version,
                details: None,
                error: Some(err.to_string()),
            };
        }
        Err(join_err) => {
            return HealthStatusDto {
                status: "unhealthy".to_string(),
                plugin_id,
                version,
                details: None,
                error: Some(format!("Healthcheck setup task failed: {}", join_err)),
            };
        }
    };

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return HealthStatusDto {
                status: "unhealthy".to_string(),
                plugin_id,
                version,
                details: None,
                error: Some(format!("Failed to spawn healthcheck subprocess: {}", e)),
            };
        }
    };

    let child_pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        if let Some(mut out) = stdout {
            use tokio::io::AsyncReadExt;
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf).await;
            buf
        } else {
            Vec::new()
        }
    });

    let stderr_task = tokio::spawn(async move {
        if let Some(mut err) = stderr {
            use tokio::io::AsyncReadExt;
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf).await;
            buf
        } else {
            Vec::new()
        }
    });

    let wait_res = tokio::time::timeout(std::time::Duration::from_secs(10), child.wait()).await;

    match wait_res {
        Err(_) => {
            if let Some(pid) = child_pid {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::plugin_manager::executor::kill_process_tree(pid);
                })
                .await;
            }
            let _ = child.kill().await;
            stdout_task.abort();
            stderr_task.abort();
            HealthStatusDto {
                status: "unhealthy".to_string(),
                plugin_id,
                version,
                details: None,
                error: Some("Healthcheck execution timed out after 10 seconds".to_string()),
            }
        }
        Ok(Err(io_err)) => HealthStatusDto {
            status: "unhealthy".to_string(),
            plugin_id,
            version,
            details: None,
            error: Some(format!("I/O error waiting on healthcheck: {}", io_err)),
        },
        Ok(Ok(status)) => {
            let stdout_bytes = stdout_task.await.unwrap_or_default();
            let stderr_bytes = stderr_task.await.unwrap_or_default();
            let stdout_str = String::from_utf8_lossy(&stdout_bytes);
            let stderr_str = String::from_utf8_lossy(&stderr_bytes);

            if status.success() {
                if let Some(val) = parse_healthcheck_value(&stdout_str) {
                    let status_str = val
                        .get("status")
                        .and_then(|s| s.as_str())
                        .unwrap_or("healthy")
                        .to_string();
                    let err_msg = val
                        .get("error")
                        .and_then(|e| e.as_str())
                        .map(ToString::to_string);
                    HealthStatusDto {
                        status: status_str,
                        plugin_id,
                        version,
                        details: Some(val),
                        error: err_msg,
                    }
                } else {
                    HealthStatusDto {
                        status: "healthy".to_string(),
                        plugin_id,
                        version,
                        details: None,
                        error: None,
                    }
                }
            } else {
                let (error_msg, details) = if let Some(val) = parse_healthcheck_value(&stderr_str) {
                    let err = val
                        .get("error")
                        .and_then(|e| e.as_str())
                        .unwrap_or(&stderr_str)
                        .to_string();
                    (err, Some(val))
                } else if let Some(val) = parse_healthcheck_value(&stdout_str) {
                    let err = val
                        .get("error")
                        .and_then(|e| e.as_str())
                        .unwrap_or(&stdout_str)
                        .to_string();
                    (err, Some(val))
                } else if !stderr_str.trim().is_empty() {
                    (stderr_str.trim().to_string(), None)
                } else if !stdout_str.trim().is_empty() {
                    (stdout_str.trim().to_string(), None)
                } else {
                    (
                        format!("Healthcheck process exited with status: {}", status),
                        None,
                    )
                };

                HealthStatusDto {
                    status: "unhealthy".to_string(),
                    plugin_id,
                    version,
                    details,
                    error: Some(error_msg),
                }
            }
        }
    }
}
