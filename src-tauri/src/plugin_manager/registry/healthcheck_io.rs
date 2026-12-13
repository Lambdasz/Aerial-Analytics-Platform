//! Imperative shell for plugin pre-flight healthcheck execution and state persistence.

use super::super::error::PluginError;
use super::super::models::{HealthStatusDto, PluginBundle, PluginSource};
use super::discovery_core::{
    resolve_healthcheck_outcome, unhealthy_dto, with_healthcheck_state, HealthcheckStateInput,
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

    persist_healthcheck_state(
        app_state.state_path.clone(),
        &bundle,
        current_enabled,
        &result,
    )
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

/// Persists healthcheck status to `plugin_state.yaml` on the blocking pool when `state_path`
/// is configured or the default state file already exists.
async fn persist_healthcheck_state(
    configured_state_path: Option<std::path::PathBuf>,
    bundle: &PluginBundle,
    enabled: bool,
    result: &HealthStatusDto,
) {
    let plugin_id = bundle.manifest.metadata.id.clone();
    let version = bundle.manifest.metadata.version.clone();
    let source = PluginSource::from_label(&bundle.source);
    let status = result.status.clone();
    let error = result.error.clone();
    let now_iso = chrono::Utc::now().to_rfc3339();

    let _ = tokio::task::spawn_blocking(move || {
        crate::plugin_manager::lifecycle::with_state_file_lock(|| {
            let Some(state_path) = configured_state_path.or_else(|| {
                Some(crate::plugin_manager::lifecycle::default_state_path()).filter(|p| p.exists())
            }) else {
                return;
            };

            let store = crate::plugin_manager::lifecycle::load_plugin_state(&state_path)
                .unwrap_or_default();
            let next_store = with_healthcheck_state(
                &store,
                &HealthcheckStateInput {
                    plugin_id: &plugin_id,
                    bundle_version: &version,
                    source,
                    enabled,
                    status: &status,
                    error_msg: error.as_deref(),
                    now_iso: &now_iso,
                },
            );
            let _ = crate::plugin_manager::lifecycle::save_plugin_state(&state_path, &next_store);
        });
    })
    .await;
}

/// Spawns a task to drain an async subprocess pipe (`stdout` or `stderr`) into a byte buffer.
fn spawn_pipe_reader<R>(pipe: Option<R>) -> tokio::task::JoinHandle<Vec<u8>>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let Some(mut reader) = pipe else {
            return Vec::new();
        };
        let mut buf = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut reader, &mut buf).await;
        buf
    })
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
    .await
    .map_err(|join_err| format!("Healthcheck setup task failed: {join_err}"))
    .and_then(|res| res.map_err(|err| err.to_string()));

    let mut cmd = match cmd_res {
        Ok(mut c) => {
            crate::plugin_manager::assets::apply_assets_env(&mut c, &plugin_id);
            c
        }
        Err(err_msg) => return unhealthy_dto(plugin_id, version, None, err_msg),
    };

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return unhealthy_dto(
                plugin_id,
                version,
                None,
                format!("Failed to spawn healthcheck subprocess: {e}"),
            );
        }
    };

    let child_pid = child.id();
    let stdout_task = spawn_pipe_reader(child.stdout.take());
    let stderr_task = spawn_pipe_reader(child.stderr.take());

    let status = match tokio::time::timeout(std::time::Duration::from_secs(10), child.wait()).await
    {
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
            return unhealthy_dto(
                plugin_id,
                version,
                None,
                "Healthcheck execution timed out after 10 seconds",
            );
        }
        Ok(Err(io_err)) => {
            return unhealthy_dto(
                plugin_id,
                version,
                None,
                format!("I/O error waiting on healthcheck: {io_err}"),
            );
        }
        Ok(Ok(status)) => status,
    };

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stdout_str = String::from_utf8_lossy(&stdout_bytes);
    let stderr_str = String::from_utf8_lossy(&stderr_bytes);

    resolve_healthcheck_outcome(
        plugin_id,
        version,
        status.success(),
        &status.to_string(),
        &stdout_str,
        &stderr_str,
    )
}
