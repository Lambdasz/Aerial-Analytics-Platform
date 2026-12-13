//! # Domain 3 (Imperative Shell): Job Launch & Sandbox Setup
//!
//! Orchestrates plugin target resolution, SQLite metadata autofill, sandbox
//! `payload.yaml` generation, subprocess spawning, and supervisor task launch.

use std::path::PathBuf;

use chrono::Utc;

use super::job_control::generate_job_id;
use super::process_runner::resolve_executable;
use super::request_validation::{
    extract_request_contract, validate_aoi, validate_mime_type, validate_parameters,
    RequestContract,
};
use super::supervisor::supervise_execution;
use super::target_lookup::autofill_image_metadata;
use super::types_and_gating::{
    build_execution_payload, extract_execution_target, resolve_effective_parameters, JobHandleDto,
    JobStatusDto, PluginExecutionTarget, StartJobRequestDto,
};
use super::{ActiveJobTracker, JobRecord};
use crate::plugin_manager::error::CommandError;

/// Internal implementation for starting an asynchronous plugin execution job.
///
/// Accepts an optional `app` handle so headless tests can execute the full gating,
/// SQLite autofill, sandbox payload, subprocess spawn, and supervision pipeline
/// without a live Tauri windowing runtime.
///
/// # Purity
/// Imperative shell: orchestrates registry read locks, blocking SQLite metadata
/// autofill, sandbox filesystem I/O, subprocess spawning, and tracker mutation.
pub(crate) async fn start_plugin_job_internal(
    mut request: StartJobRequestDto,
    app: Option<tauri::AppHandle>,
    state: &crate::AppState,
) -> Result<JobHandleDto, CommandError> {
    let (target, contract, effective_parameters) =
        resolve_plugin_target_and_params(&request.plugin_id, &request.parameters, state).await?;
    // Reject a request the plugin's own contract forbids before any sandbox
    // or process exists; form values are normalised to their declared types.
    validate_mime_type(&contract.supported_mime_types, &request.mime_type)?;
    validate_aoi(request.aoi.as_ref())?;
    request.parameters = validate_parameters(&contract.parameter_defs, &effective_parameters)?;
    validate_and_autofill_request(&mut request, state).await?;

    let job_id = generate_job_id();
    let (output_dir, payload_path, result_path) =
        prepare_sandbox_payload(&job_id, &request).await?;

    let mut cmd = {
        let plugin_dir = target.plugin_dir.clone();
        let entrypoint = target.entrypoint.clone();
        let runtime_type = target.runtime_type.clone();
        let payload_path_owned = payload_path.clone();
        let result_path_owned = result_path.clone();
        let cmd_res = tokio::task::spawn_blocking(move || {
            resolve_executable(
                &plugin_dir,
                &entrypoint,
                &runtime_type,
                &payload_path_owned,
                &result_path_owned,
            )
        })
        .await
        .map_err(|e| CommandError {
            code: "SPAWN_FAILED".to_string(),
            message: format!("Plugin executable resolution task failed: {}", e),
        });
        match cmd_res {
            Ok(Ok(mut c)) => {
                crate::plugin_manager::assets::apply_assets_env(&mut c, &request.plugin_id);
                c
            }
            Ok(Err(err)) => {
                let _ = tokio::fs::remove_dir_all(&output_dir).await;
                return Err(err.into());
            }
            Err(err) => {
                let _ = tokio::fs::remove_dir_all(&output_dir).await;
                return Err(err);
            }
        }
    };

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&output_dir).await;
            return Err(CommandError {
                code: "SPAWN_FAILED".to_string(),
                message: format!("Failed to spawn plugin subprocess: {}", e),
            });
        }
    };
    let child_pid = child.id();

    // Register JobRecord before spawning supervisor_task so fast-exiting plugins
    // always find their entry in state.jobs and never lose completion state.
    {
        let mut tracker = state.jobs.write().await;
        tracker.jobs.insert(
            job_id.clone(),
            JobRecord {
                job_id: job_id.clone(),
                plugin_id: request.plugin_id.clone(),
                status: JobStatusDto::Running {
                    progress_pct: 0,
                    stage: "spawning".to_string(),
                },
                result: None,
                started_at: Utc::now().to_rfc3339(),
                abort_handle: None,
                child_pid,
                output_dir: Some(output_dir.clone()),
            },
        );
    }

    let supervisor_task = spawn_supervisor_task(
        child,
        job_id.clone(),
        result_path,
        output_dir,
        target.timeout_seconds,
        app,
        state.jobs.clone(),
    );

    {
        let mut tracker = state.jobs.write().await;
        if let Some(record) = tracker.jobs.get_mut(&job_id) {
            record.abort_handle = Some(supervisor_task.abort_handle());
        }
    }

    Ok(JobHandleDto {
        job_id,
        plugin_id: request.plugin_id,
        status: "running".to_string(),
    })
}

/// Acquires a short read lock on `state.plugins` and delegates pure execution
/// gating, target extraction ([`extract_execution_target`]), contract projection
/// ([`extract_request_contract`]), and three-layer parameter resolution
/// ([`resolve_effective_parameters`]).
async fn resolve_plugin_target_and_params(
    plugin_id: &str,
    overrides: &std::collections::HashMap<String, serde_json::Value>,
    state: &crate::AppState,
) -> Result<
    (
        PluginExecutionTarget,
        RequestContract,
        std::collections::HashMap<String, serde_json::Value>,
    ),
    CommandError,
> {
    let registry = state.plugins.read().await;
    let target = extract_execution_target(plugin_id, &registry)?;
    let contract = extract_request_contract(plugin_id, &registry)?;
    let effective_parameters = registry
        .plugins
        .get(plugin_id)
        .map(|bundle| {
            resolve_effective_parameters(
                &bundle.parameters_raw,
                &bundle.custom_parameters,
                overrides,
            )
        })
        .unwrap_or_else(|| overrides.clone());
    Ok((target, contract, effective_parameters))
}

/// Validates target image existence on disk and backfills missing EXIF/image
/// metadata from SQLite when the caller omitted `request.metadata`.
async fn validate_and_autofill_request(
    request: &mut StartJobRequestDto,
    state: &crate::AppState,
) -> Result<(), CommandError> {
    let target_img = PathBuf::from(&request.target_image_path);
    if !tokio::fs::try_exists(&target_img).await.unwrap_or(false) {
        return Err(CommandError {
            code: "IMAGE_NOT_FOUND".to_string(),
            message: format!("Target image file not found: {:?}", target_img),
        });
    }

    // Callers that did not decode EXIF can still get complete payloads:
    // fill resolution/GPS/altitude/timestamp from the imported image row.
    if request.metadata.is_none() {
        let db = state.db.clone();
        let target_path = request.target_image_path.clone();
        request.metadata = tokio::task::spawn_blocking(move || {
            let conn = db.lock().map_err(|_| CommandError {
                code: "STATE_ERROR".to_string(),
                message: "Database lock poisoned while resolving image metadata".to_string(),
            })?;
            Ok::<_, CommandError>(autofill_image_metadata(&conn, &target_path))
        })
        .await
        .map_err(|e| CommandError {
            code: "STATE_ERROR".to_string(),
            message: format!("Image metadata lookup task failed: {}", e),
        })??;
    }

    Ok(())
}

/// Creates a sandboxed output directory under [`super::job_root`], constructs the canonical execution
/// payload via [`build_execution_payload`], and writes `payload.yaml` to disk.
async fn prepare_sandbox_payload(
    job_id: &str,
    request: &StartJobRequestDto,
) -> Result<(PathBuf, PathBuf, PathBuf), CommandError> {
    let prefix = format!("{}_", job_id);
    let root = super::job_root();
    let output_dir = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&root).map_err(|e| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!("Failed to create the plugin run folder: {}", e),
        })?;
        tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(&root)
            .map(|dir| dir.keep())
            .map_err(|e| CommandError {
                code: "IO_ERROR".to_string(),
                message: format!("Failed to create sandboxed output directory: {}", e),
            })
    })
    .await
    .map_err(|e| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Sandbox setup task failed: {}", e),
    })??;

    let payload = build_execution_payload(job_id, &output_dir, request)?;
    let payload_path = output_dir.join("payload.yaml");
    let result_path = output_dir.join("result.yaml");

    let payload_str = serde_yaml::to_string(&payload).map_err(|e| CommandError {
        code: "SERIALIZATION_ERROR".to_string(),
        message: format!("Failed to serialize execution payload: {}", e),
    })?;

    tokio::fs::write(&payload_path, payload_str)
        .await
        .map_err(|e| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!("Failed to write payload.yaml: {}", e),
        })?;

    Ok((output_dir, payload_path, result_path))
}

/// Spawns the asynchronous supervisor task that awaits subprocess completion,
/// updates `ActiveJobTracker`, and emits `plugin://completed` IPC events.
fn spawn_supervisor_task(
    child: tokio::process::Child,
    job_id: String,
    result_path: PathBuf,
    output_dir: PathBuf,
    timeout_secs: u64,
    app: Option<tauri::AppHandle>,
    tracker_arc: std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let res = supervise_execution(
            child,
            job_id.clone(),
            result_path,
            output_dir,
            timeout_secs,
            app.clone(),
            tracker_arc.clone(),
        )
        .await;

        let mut tracker = tracker_arc.write().await;
        if let Some(record) = tracker.jobs.get_mut(&job_id) {
            use tauri::Emitter;
            match res {
                Ok(dto) => {
                    if dto.status == "failure" {
                        record.status = JobStatusDto::Failed {
                            error: dto
                                .error
                                .clone()
                                .unwrap_or_else(|| "Plugin reported execution failure".to_string()),
                        };
                    } else {
                        record.status = JobStatusDto::Completed {
                            execution_time_ms: dto.execution_time_ms,
                        };
                    }
                    record.result = Some(dto.clone());
                    // The pid is stale from now on: never signal it again.
                    record.child_pid = None;
                    if let Some(ref app_handle) = app {
                        let _ = app_handle.emit("plugin://completed", &dto);
                    }
                }
                Err(err) => {
                    let err_msg = err.to_string();
                    record.status = JobStatusDto::Failed {
                        error: err_msg.clone(),
                    };
                    record.child_pid = None;
                    if let Some(ref app_handle) = app {
                        let _ = app_handle.emit(
                            "plugin://completed",
                            serde_json::json!({
                                "job_id": job_id,
                                "status": "failure",
                                "error": err_msg,
                            }),
                        );
                    }
                }
            }
        }
    })
}
