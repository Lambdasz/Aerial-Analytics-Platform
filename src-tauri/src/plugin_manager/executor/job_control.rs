//! # Domain 3 (Imperative Shell): Job Control, Polling & Progress Emission
//!
//! Cancellation (`abort_plugin_job_internal`), status/result polling, IPC
//! progress emission, and execution ID generation.

use chrono::Utc;
use uuid::Uuid;

use super::process_runner::kill_process_tree;
use super::types_and_gating::{JobProgress, JobStatusDto};
use crate::plugin_manager::error::{CommandError, PluginError};
use crate::plugin_manager::models::StandardJobResultDto;

/// Internal helper that aborts an in-flight job, releases `state.jobs` before
/// blocking cleanup, and kills the OS process tree + removes sandbox outputs on
/// `tokio::task::spawn_blocking`.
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

        // Abort async supervisor task
        if let Some(ref handle) = record.abort_handle {
            handle.abort();
        }

        // Forcibly terminate child OS process tree. Only for jobs that can still
        // be running: finished jobs keep no pid, and a stale pid could now belong
        // to an unrelated process (a negated pid would target its whole group).
        let finished = matches!(
            record.status,
            JobStatusDto::Completed { .. } | JobStatusDto::Failed { .. } | JobStatusDto::Aborted
        );
        let pid = if finished {
            record.child_pid = None;
            None
        } else {
            record.child_pid.take()
        };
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
