//! # Domain 3: Async Execution, Progress & Output Resolution
//!
//! **Role**: Subprocess Supervisor & Isolation Engineer (Pure Core + Imperative Shell & Facade)
//!
//! Responsible for:
//! - M2.7: Plugin job execution (spawn subprocess, enforce timeout)
//! - M2.9: Error isolation (a crashing plugin MUST NOT crash the host)
//!
//! ## Purity Boundary
//!
//! Pure domain logic (execution DTOs, gating, target extraction, payload
//! construction, progress parsing/throttling, kill-target guards, and YAML
//! result parsing) lives in [`types_and_gating`] and [`parsing_and_guards`].
//! All Tauri IPC command handling, `AppState` / `tokio::sync::RwLock` state
//! synchronization, `rusqlite` metadata lookups, filesystem I/O, sandbox
//! creation, subprocess spawning/supervision, and OS process-tree signaling
//! live in [`job_launch`], [`job_control`], [`target_lookup`],
//! [`process_runner`], and [`supervisor`].
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/03_DOMAIN_3_EXECUTION_SUPERVISOR.md`

mod job_control;
mod job_launch;
mod parsing_and_guards;
mod process_runner;
mod supervisor;
mod target_lookup;
#[cfg(test)]
mod tests;
mod types_and_gating;

use std::collections::HashMap;
use std::path::PathBuf;

use super::error::CommandError;
use super::models::StandardJobResultDto;

pub use job_control::emit_job_progress;
pub(crate) use job_control::{
    abort_plugin_job_internal, get_job_result_internal, get_job_status_internal,
};
pub(crate) use job_launch::start_plugin_job_internal;
pub(crate) use process_runner::{build_plugin_command, kill_process_tree};
pub use types_and_gating::{JobHandleDto, JobProgress, JobStatusDto, StartJobRequestDto};

/// Internal record stored per active or completed job.
#[derive(Debug, Clone)]
pub struct JobRecord {
    pub job_id: String,
    pub plugin_id: String,
    pub status: JobStatusDto,
    /// Populated once job reaches `Completed` state.
    pub result: Option<StandardJobResultDto>,
    pub started_at: String,
    /// Async abort handle to cancel Tokio supervisor task.
    pub abort_handle: Option<tokio::task::AbortHandle>,
    /// Child process ID (for process tree termination).
    pub child_pid: Option<u32>,
    /// Sandboxed output directory for cleanup on abort.
    pub output_dir: Option<PathBuf>,
}

/// Shared state managed by Tauri's `.manage()` via `Arc<RwLock<ActiveJobTracker>>`.
///
/// Stores all in-flight and recently completed jobs so the UI can poll or
/// re-attach after a page navigation.
#[derive(Debug, Default)]
pub struct ActiveJobTracker {
    pub jobs: HashMap<String, JobRecord>,
}

impl ActiveJobTracker {
    /// Creates an empty active-job tracker map.
    ///
    /// # Purity
    /// Pure constructor for an empty in-memory map.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Initiates an asynchronous plugin analysis job.
///
/// Serves as the primary execution launcher exposed to the frontend via Tauri IPC (`invoke("start_plugin_job", { request })`).
///
/// # Purity
/// Impure Tauri IPC command handler; delegates to [`start_plugin_job_internal`].
#[tauri::command]
pub async fn start_plugin_job(
    request: StartJobRequestDto,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<JobHandleDto, CommandError> {
    start_plugin_job_internal(request, Some(app), &state).await
}

/// Forcibly terminates an in-flight plugin job.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates to [`abort_plugin_job_internal`].
#[tauri::command]
pub async fn abort_plugin_job(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    abort_plugin_job_internal(&job_id, &state).await
}

/// Polls the current lifecycle state of a job.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates to [`get_job_status_internal`].
#[tauri::command]
pub async fn get_job_status(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<JobStatusDto, CommandError> {
    get_job_status_internal(&job_id, &state)
        .await
        .map_err(Into::into)
}

/// Delivers the full analytical result to downstream modules.
///
/// # Purity
/// Impure Tauri IPC command handler; delegates to [`get_job_result_internal`].
#[tauri::command]
pub async fn get_job_result(
    job_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<StandardJobResultDto, CommandError> {
    get_job_result_internal(&job_id, &state)
        .await
        .map_err(Into::into)
}
