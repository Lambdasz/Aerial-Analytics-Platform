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
//! result parsing) lives in `types_and_gating` and `parsing_and_guards`.
//! All `AppState` / `tokio::sync::RwLock` state synchronization, Diesel
//! `ResultStore` metadata lookups, filesystem I/O, sandbox creation, subprocess
//! spawning/supervision, and OS process-tree signaling live in `job_launch`,
//! `job_control`, `target_lookup`, `process_runner`, and `supervisor`.
//! Tauri IPC command wrappers live in `commands::plugins`.
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/03_DOMAIN_3_EXECUTION_SUPERVISOR.md`

mod job_control;
mod job_launch;
mod job_retention;
mod job_sweep_io;
mod parsing_and_guards;
mod process_runner;
mod request_validation;
mod supervisor;
mod target_lookup;
#[cfg(test)]
mod tests;
mod types_and_gating;

use std::collections::HashMap;
use std::path::PathBuf;

use super::models::StandardJobResultDto;

pub use crate::commands::plugins::{get_job_result, start_plugin_job};
pub use job_control::emit_job_progress;
pub(crate) use job_control::{
    abort_plugin_job_internal, get_job_result_internal, get_job_status_internal, run_job_and_wait,
};
pub(crate) use job_launch::start_plugin_job_internal;
pub(crate) use job_retention::{
    resolve_retention_settings, JOB_RETENTION_ENV, MANUAL_CLEANUP_MIN_AGE,
};
pub(crate) use job_sweep_io::{
    collect_tracker_output_dirs, default_cleanup_roots, execute_unreferenced_cleanup, job_root,
    preview_unreferenced_cleanup, read_retention_config, retention_config_path,
    write_retention_config,
};
pub use job_sweep_io::{
    init_job_root, init_retention_config_path, sweep_stale_job_dirs, sweep_startup_job_dirs,
};
pub(crate) use process_runner::{build_plugin_command, kill_process_tree};
pub(crate) use request_validation::validate_parameters;
#[allow(unused_imports)]
pub(crate) use types_and_gating::resolve_effective_parameters;
pub use types_and_gating::{
    JobHandleDto, JobProgress, JobStatusDto, RetentionConfigStatus, RetentionPolicy,
    RetentionSettingsDto, RetentionSource, RunCleanupPreviewDto, RunCleanupReportDto,
    StartJobRequestDto,
};

/// Internal record stored per active or completed job.
#[derive(Debug, Clone)]
pub struct JobRecord {
    /// Primary key of the import job.
    pub job_id: String,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Current status of the job.
    pub status: JobStatusDto,
    /// Populated once job reaches `Completed` state.
    pub result: Option<StandardJobResultDto>,
    /// Time the job started (RFC 3339).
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
    /// Jobs by id.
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
