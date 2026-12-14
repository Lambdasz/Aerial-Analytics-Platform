//! # Domain 3 (Imperative Shell): Job Control, Polling & Progress Emission
//!
//! Cancellation (`abort_plugin_job_internal`), status/result polling, IPC
//! progress emission, and execution ID generation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use super::job_launch::start_plugin_job_internal;
use super::process_runner::kill_process_tree;
use super::types_and_gating::{JobProgress, JobStatusDto, StartJobRequestDto};
use crate::plugin_manager::error::{CommandError, PluginError};
use crate::plugin_manager::models::StandardJobResultDto;
use crate::plugin_manager::result_store::ResultStore;

/// Internal helper that aborts an in-flight job, releases `state.jobs` before
/// blocking cleanup, and kills the OS process tree + removes sandbox outputs on
/// `tokio::task::spawn_blocking`. A job that already finished is left untouched
/// (status and run folder), since stored results may reference its artifacts.
///
/// # Purity
/// Imperative shell: mutates shared job tracker under short async write lock and
/// offloads OS process termination and filesystem cleanup to blocking threads.
pub(crate) async fn abort_plugin_job_internal(
    job_id: &str,
    state: &crate::AppState,
) -> Result<(), CommandError> {
    let (pid_to_kill, output_dir_to_remove) = {
        let mut tracker = state.jobs.write().await;
        let record = tracker
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| PluginError::JobNotFound(job_id.to_string()))?;

        // A finished job is left as it is: a stored result may reference the
        // artifacts in its folder, and its status is already final. A stale pid
        // could also belong to an unrelated process by now.
        if record.status.is_terminal() {
            return Ok(());
        }

        // Abort async supervisor task
        if let Some(ref handle) = record.abort_handle {
            handle.abort();
        }

        // Forcibly terminate child OS process tree.
        let pid = record.child_pid.take();
        let dir = record.output_dir.clone();
        record.status = JobStatusDto::Aborted;
        (pid, dir)
    };

    if pid_to_kill.is_some() || output_dir_to_remove.is_some() {
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(pid) = pid_to_kill {
                kill_process_tree(pid);
            }
            if let Some(dir) = output_dir_to_remove {
                let _ = std::fs::remove_dir_all(dir);
            }
        })
        .await;
    }

    Ok(())
}

/// Reads the current lifecycle state of a job from `app_state.jobs`.
///
/// # Purity
/// Imperative shell: reads shared async `AppState.jobs` lock.
pub(crate) async fn get_job_status_internal(
    job_id: &str,
    app_state: &crate::AppState,
) -> Result<JobStatusDto, PluginError> {
    let tracker = app_state.jobs.read().await;
    let record = tracker
        .jobs
        .get(job_id)
        .ok_or_else(|| PluginError::JobNotFound(job_id.to_string()))?;
    Ok(record.status.clone())
}

/// Reads the completed analytical result of a job from `app_state.jobs`.
///
/// # Purity
/// Imperative shell: reads shared async `AppState.jobs` lock.
pub(crate) async fn get_job_result_internal(
    job_id: &str,
    app_state: &crate::AppState,
) -> Result<StandardJobResultDto, CommandError> {
    let tracker = app_state.jobs.read().await;
    let record = tracker
        .jobs
        .get(job_id)
        .ok_or_else(|| PluginError::JobNotFound(job_id.to_string()))?;

    match &record.status {
        JobStatusDto::Completed { .. } => record.result.clone().ok_or_else(|| CommandError {
            code: "RESULT_MISSING".to_string(),
            message: format!("Job '{}' is completed but result is missing", job_id),
        }),
        _ => Err(PluginError::NotCompleted(job_id.to_string()).into()),
    }
}

/// Launches one plugin job and awaits its terminal result while monitoring `cancel`.
///
/// If `cancel` becomes `true` while the job is still queued or running, calls
/// [`abort_plugin_job_internal`] to terminate the subprocess tree and clean up its
/// sandbox directory, then returns a `CANCELLED` [`CommandError`].
///
/// # Purity
/// Imperative shell: spawns an isolated subprocess via [`start_plugin_job_internal`],
/// polls `state.jobs` asynchronously, and aborts the child process tree on cancellation.
pub(crate) async fn run_job_and_wait(
    request: StartJobRequestDto,
    app: Option<tauri::AppHandle>,
    state: &crate::AppState,
    result_store: &ResultStore,
    cancel: &AtomicBool,
) -> Result<StandardJobResultDto, CommandError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(command_error(
            "CANCELLED",
            "Plugin execution cancelled before launch",
        ));
    }

    let handle = start_plugin_job_internal(request, app, state, result_store).await?;

    loop {
        let snapshot = {
            let tracker = state.jobs.read().await;
            tracker
                .jobs
                .get(&handle.job_id)
                .map(|record| (record.status.clone(), record.result.clone()))
        };

        if let Some(finished) = finished_job_result(&handle.job_id, snapshot) {
            return finished;
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = abort_plugin_job_internal(&handle.job_id, state).await;
            return Err(command_error(
                "CANCELLED",
                "Plugin execution cancelled by user",
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Builds a [`CommandError`] from a stable code and a message.
///
/// # Purity
/// Pure constructor.
fn command_error(code: &str, message: impl Into<String>) -> CommandError {
    CommandError {
        code: code.to_string(),
        message: message.into(),
    }
}

/// What a polled job snapshot means for a caller that waits for the job.
///
/// Returns `None` while the job is still queued or running (keep polling),
/// otherwise the final result or the error that ends the wait.
///
/// # Purity
/// Pure deterministic projection; zero I/O.
fn finished_job_result(
    job_id: &str,
    snapshot: Option<(JobStatusDto, Option<StandardJobResultDto>)>,
) -> Option<Result<StandardJobResultDto, CommandError>> {
    let Some((status, result)) = snapshot else {
        return Some(Err(PluginError::JobNotFound(job_id.to_string()).into()));
    };
    match status {
        JobStatusDto::Queued | JobStatusDto::Running { .. } => None,
        JobStatusDto::Completed { .. } => Some(result.ok_or_else(|| {
            command_error(
                "RESULT_MISSING",
                format!("Job '{job_id}' completed without a result"),
            )
        })),
        JobStatusDto::Failed { error } => Some(Err(command_error("EXECUTION_ERROR", error))),
        JobStatusDto::Aborted => Some(Err(command_error(
            "CANCELLED",
            format!("Job '{job_id}' was aborted"),
        ))),
    }
}

/// Emits a real-time job progress event to the frontend over Tauri IPC.
///
/// Streams progress payloads emitted by child subprocesses to listening UI components via Tauri's event bus.
///
/// # Purity
/// Impure IPC side effect: emits `"plugin://progress"` over Tauri's `AppHandle`.
pub fn emit_job_progress(
    app: &tauri::AppHandle,
    progress: &JobProgress,
) -> Result<(), CommandError> {
    use tauri::Emitter;
    app.emit("plugin://progress", progress)
        .map_err(|e| CommandError {
            code: "IPC_EMIT_FAILED".to_string(),
            message: format!("Failed to emit progress event: {}", e),
        })
}

/// Generates a unique, time-stamped execution ID.
///
/// Format: `exec_<YYYYMMDD>_<uuid_v4_short>`
///
/// # Purity
/// Impure: reads the `Utc::now()` system clock and `Uuid::new_v4()` RNG.
pub(super) fn generate_job_id() -> String {
    let date = Utc::now().format("%Y%m%d");
    let uid = &Uuid::new_v4().to_string()[..8];
    format!("exec_{}_{}", date, uid)
}
