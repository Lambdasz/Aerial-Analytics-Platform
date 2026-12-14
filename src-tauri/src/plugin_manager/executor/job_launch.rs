//! # Domain 3 (Imperative Shell): Job Launch & Sandbox Setup
//!
//! Orchestrates plugin target resolution, SQLite metadata autofill, sandbox
//! `payload.yaml` generation, subprocess spawning, and supervisor task launch.

use std::path::{Path, PathBuf};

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
    build_execution_payload, extract_execution_target, resolve_completion_outcome,
    resolve_effective_parameters, CompletionEvent, CompletionOutcome, JobHandleDto, JobStatusDto,
    PluginExecutionTarget, StartJobRequestDto,
};
use super::{ActiveJobTracker, JobRecord};
use crate::plugin_manager::error::CommandError;

/// Builds a [`CommandError`] from a stable code and a message.
///
/// # Purity
/// Pure constructor.
fn cmd_err(code: &str, message: impl Into<String>) -> CommandError {
    CommandError {
        code: code.to_string(),
        message: message.into(),
    }
}

/// Runs blocking work on the blocking pool and flattens the join error into a
/// [`CommandError`] (`"<what> task failed: <error>"`) under `code`.
async fn run_blocking<T, F>(
    code: &'static str,
    what: &'static str,
    work: F,
) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| cmd_err(code, format!("{what} task failed: {e}")))?
}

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
    request: StartJobRequestDto,
    app: Option<tauri::AppHandle>,
    state: &crate::AppState,
) -> Result<JobHandleDto, CommandError> {
    let (target, contract, effective_parameters) =
        resolve_plugin_target_and_params(&request.plugin_id, &request.parameters, state).await?;
    let request = prepare_request(request, &contract, &effective_parameters, state).await?;

    let job_id = generate_job_id();
    let (output_dir, payload_path, result_path) =
        prepare_sandbox_payload(&job_id, &request).await?;

    let child = spawn_plugin_process(
        &target,
        &request.plugin_id,
        &payload_path,
        &result_path,
        &output_dir,
    )
    .await?;

    // Register JobRecord before spawning supervisor_task so fast-exiting plugins
    // always find their entry in state.jobs and never lose completion state.
    register_job(state, &job_id, &request.plugin_id, child.id(), &output_dir).await;

    let supervisor_task = spawn_supervisor_task(
        child,
        job_id.clone(),
        result_path,
        output_dir,
        target.timeout_seconds,
        app,
        state.jobs.clone(),
    );

    if let Some(record) = state.jobs.write().await.jobs.get_mut(&job_id) {
        record.abort_handle = Some(supervisor_task.abort_handle());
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

/// Rejects a request the plugin's own contract forbids before any sandbox or
/// process exists, normalises form values to their declared types, then
/// checks the image and backfills its metadata.
async fn prepare_request(
    request: StartJobRequestDto,
    contract: &RequestContract,
    effective_parameters: &std::collections::HashMap<String, serde_json::Value>,
    state: &crate::AppState,
) -> Result<StartJobRequestDto, CommandError> {
    validate_mime_type(&contract.supported_mime_types, &request.mime_type)?;
    validate_aoi(request.aoi.as_ref())?;
    let parameters = validate_parameters(&contract.parameter_defs, effective_parameters)?;
    validate_and_autofill_request(
        StartJobRequestDto {
            parameters,
            ..request
        },
        state,
    )
    .await
}

/// Fails with `IMAGE_NOT_FOUND` unless the target image exists on disk.
async fn ensure_target_image_exists(path: &str) -> Result<(), CommandError> {
    let target_img = Path::new(path);
    if tokio::fs::try_exists(target_img).await.unwrap_or(false) {
        return Ok(());
    }
    Err(cmd_err(
        "IMAGE_NOT_FOUND",
        format!("Target image file not found: {:?}", target_img),
    ))
}

/// Reads the image's stored EXIF/image metadata under the shared SQLite lock.
///
/// # Purity
/// Impure: takes the database mutex and runs a synchronous query.
fn autofill_metadata_from_db(
    db: &std::sync::Mutex<rusqlite::Connection>,
    image_path: &str,
) -> Result<Option<serde_json::Value>, CommandError> {
    let conn = db.lock().map_err(|_| {
        cmd_err(
            "STATE_ERROR",
            "Database lock poisoned while resolving image metadata",
        )
    })?;
    Ok(autofill_image_metadata(&conn, image_path))
}

/// Runs [`autofill_metadata_from_db`] on a blocking thread.
async fn lookup_image_metadata(
    image_path: &str,
    state: &crate::AppState,
) -> Result<Option<serde_json::Value>, CommandError> {
    let db = state.db.clone();
    let path = image_path.to_string();
    run_blocking("STATE_ERROR", "Image metadata lookup", move || {
        autofill_metadata_from_db(&db, &path)
    })
    .await
}

/// Validates target image existence on disk and backfills missing EXIF/image
/// metadata from SQLite when the caller omitted `request.metadata`.
async fn validate_and_autofill_request(
    request: StartJobRequestDto,
    state: &crate::AppState,
) -> Result<StartJobRequestDto, CommandError> {
    ensure_target_image_exists(&request.target_image_path).await?;

    // Callers that did not decode EXIF can still get complete payloads:
    // fill resolution/GPS/altitude/timestamp from the imported image row.
    if request.metadata.is_some() {
        return Ok(request);
    }
    let metadata = lookup_image_metadata(&request.target_image_path, state).await?;
    Ok(StartJobRequestDto {
        metadata,
        ..request
    })
}

/// Creates a sandboxed output directory under [`super::job_root`], constructs the canonical execution
/// payload via [`build_execution_payload`], and writes `payload.yaml` to disk.
async fn prepare_sandbox_payload(
    job_id: &str,
    request: &StartJobRequestDto,
) -> Result<(PathBuf, PathBuf, PathBuf), CommandError> {
    let prefix = format!("{}_", job_id);
    let root = super::job_root();
    let output_dir = run_blocking("IO_ERROR", "Sandbox setup", move || {
        std::fs::create_dir_all(&root).map_err(|e| {
            cmd_err(
                "IO_ERROR",
                format!("Failed to create the plugin run folder: {}", e),
            )
        })?;
        tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(&root)
            .map(|dir| dir.keep())
            .map_err(|e| {
                cmd_err(
                    "IO_ERROR",
                    format!("Failed to create sandboxed output directory: {}", e),
                )
            })
    })
    .await?;

    let payload = build_execution_payload(job_id, &output_dir, request)?;
    let payload_path = output_dir.join("payload.yaml");
    let result_path = output_dir.join("result.yaml");

    let payload_str = serde_yaml::to_string(&payload).map_err(|e| {
        cmd_err(
            "SERIALIZATION_ERROR",
            format!("Failed to serialize execution payload: {}", e),
        )
    })?;

    tokio::fs::write(&payload_path, payload_str)
        .await
        .map_err(|e| cmd_err("IO_ERROR", format!("Failed to write payload.yaml: {}", e)))?;

    Ok((output_dir, payload_path, result_path))
}

/// Resolves the plugin executable, gives it its assets folder and spawns it.
///
/// Any failure removes `output_dir` first, so a job that never started leaves
/// no sandbox behind.
async fn spawn_plugin_process(
    target: &PluginExecutionTarget,
    plugin_id: &str,
    payload_path: &Path,
    result_path: &Path,
    output_dir: &Path,
) -> Result<tokio::process::Child, CommandError> {
    let launched = start_resolved_command(target, plugin_id, payload_path, result_path).await;
    if launched.is_err() {
        let _ = tokio::fs::remove_dir_all(output_dir).await;
    }
    launched
}

async fn start_resolved_command(
    target: &PluginExecutionTarget,
    plugin_id: &str,
    payload_path: &Path,
    result_path: &Path,
) -> Result<tokio::process::Child, CommandError> {
    let (plugin_dir, entrypoint, runtime_type) = (
        target.plugin_dir.clone(),
        target.entrypoint.clone(),
        target.runtime_type.clone(),
    );
    let (payload_path, result_path) = (payload_path.to_path_buf(), result_path.to_path_buf());
    let mut cmd = run_blocking("SPAWN_FAILED", "Plugin executable resolution", move || {
        resolve_executable(
            &plugin_dir,
            &entrypoint,
            &runtime_type,
            &payload_path,
            &result_path,
        )
        .map_err(CommandError::from)
    })
    .await?;
    crate::plugin_manager::assets::apply_assets_env(&mut cmd, plugin_id);
    cmd.spawn().map_err(|e| {
        cmd_err(
            "SPAWN_FAILED",
            format!("Failed to spawn plugin subprocess: {}", e),
        )
    })
}

/// Inserts the `Running` record of a freshly spawned job into the tracker.
async fn register_job(
    state: &crate::AppState,
    job_id: &str,
    plugin_id: &str,
    child_pid: Option<u32>,
    output_dir: &Path,
) {
    state.jobs.write().await.jobs.insert(
        job_id.to_string(),
        JobRecord {
            job_id: job_id.to_string(),
            plugin_id: plugin_id.to_string(),
            status: JobStatusDto::Running {
                progress_pct: 0,
                stage: "spawning".to_string(),
            },
            result: None,
            started_at: Utc::now().to_rfc3339(),
            abort_handle: None,
            child_pid,
            output_dir: Some(output_dir.to_path_buf()),
        },
    );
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
    tokio::spawn(run_supervisor_job(
        child,
        job_id,
        result_path,
        output_dir,
        timeout_secs,
        app,
        tracker_arc,
    ))
}

/// Supervises one job to its end, records the outcome, then announces it.
async fn run_supervisor_job(
    child: tokio::process::Child,
    job_id: String,
    result_path: PathBuf,
    output_dir: PathBuf,
    timeout_secs: u64,
    app: Option<tauri::AppHandle>,
    tracker_arc: std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
) {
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
    let outcome = resolve_completion_outcome(&job_id, res);

    // The tracker lock is released inside `record_job_completion` before
    // emitting, so a slow event listener never blocks other jobs. A record
    // that is gone (aborted and cleaned up) is not announced.
    let Some(event) = record_job_completion(&tracker_arc, &job_id, outcome).await else {
        return;
    };
    if let Some(app_handle) = app.as_ref() {
        emit_completion_event(app_handle, &event);
    }
}

/// Stores the outcome on the job's record and returns the event to announce,
/// or `None` when the record no longer exists.
async fn record_job_completion(
    tracker_arc: &tokio::sync::RwLock<ActiveJobTracker>,
    job_id: &str,
    outcome: CompletionOutcome,
) -> Option<CompletionEvent> {
    let mut tracker = tracker_arc.write().await;
    let record = tracker.jobs.get_mut(job_id)?;
    record.status = outcome.status;
    record.result = outcome.result;
    // The pid is stale from now on: never signal it again.
    record.child_pid = None;
    Some(outcome.event)
}

/// Emits `plugin://completed` for a recorded outcome.
fn emit_completion_event(app_handle: &tauri::AppHandle, event: &CompletionEvent) {
    use tauri::Emitter;
    let _ = match event {
        CompletionEvent::Result(dto) => app_handle.emit("plugin://completed", dto),
        CompletionEvent::Failure(payload) => app_handle.emit("plugin://completed", payload),
    };
}
