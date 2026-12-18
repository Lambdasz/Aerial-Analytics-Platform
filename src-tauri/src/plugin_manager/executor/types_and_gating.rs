//! # Domain 3 (Pure Core): Execution DTOs, Target Extraction & Payload Construction
//!
//! Pure functional core for plugin execution DTOs, execution gating,
//! target extraction, and `payload.yaml` construction.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, RNG,
//! process signaling, or app state access.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{
    extract_parameters_slice, ExecutionPayload, ExecutionTarget, PluginBundle, StandardJobResultDto,
};
use crate::plugin_manager::registry::PluginRegistry;

/// Analysis request delivered by the Frontend or Modules 1 & 3.
///
/// Passed as the argument to `start_plugin_job`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartJobRequestDto {
    /// Unique plugin slug, e.g. `"rgb-vegetation-exg"`.
    pub plugin_id: String,
    /// Optional parent flight session / project ID.
    pub session_id: Option<String>,
    /// Absolute filesystem path to the source aerial RGB image.
    pub target_image_path: String,
    /// MIME type of the source image (`"image/jpeg"`, `"image/png"`, `"image/tiff"`).
    pub mime_type: String,
    /// Optional user-selected bounding geometry (RFC 7946 GeoJSON).
    pub aoi: Option<serde_json::Value>,
    /// User-configured parameter values corresponding to the plugin's `plugin.yaml` parameters.
    pub parameters: HashMap<String, serde_json::Value>,
    /// Optional decoded metadata (resolution, GPS, altitude, timestamp) conforming to `execution_payload.schema.yaml`.
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

/// Instant return handle from `start_plugin_job`.
///
/// Returned immediately (non-blocking) so the UI can track the job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobHandleDto {
    /// Unique execution ID, e.g. `"exec_20260916_<uuid>"`.
    pub job_id: String,
    /// Plugin that was invoked.
    pub plugin_id: String,
    /// Initial state: `"queued"` or `"running"`.
    pub status: String,
}

/// Real-time progress event streamed from the plugin's stdout over IPC.
///
/// Emitted as: `app.emit("plugin://progress", JobProgress { ... })`
///
/// Plugins signal progress by writing flow-YAML or JSON to stdout:
/// ```text
/// PROGRESS: {job_id: "...", percent: 45, stage: "evaluating_index"}
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobProgress {
    /// Matches the `job_id` returned by `start_plugin_job`.
    pub job_id: String,
    /// Completion percentage: 0–100.
    pub percent: u8,
    /// Human-readable stage label, e.g. `"preprocessing"`, `"saving_mask"`.
    pub stage: String,
}

/// Current lifecycle state of a job — returned by `get_job_status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", content = "data")]
pub enum JobStatusDto {
    /// Queued, not yet spawned.
    Queued,
    /// Subprocess is running; streaming progress.
    Running {
        /// Progress in percent.
        progress_pct: u8,
        /// Current stage reported by the plugin.
        stage: String,
    },
    /// Subprocess exited successfully; result is ready.
    Completed {
        /// Run time in milliseconds.
        execution_time_ms: u64,
    },
    /// Subprocess exited with an error or produced invalid output.
    Failed {
        /// Error message.
        error: String,
    },
    /// Job was killed by `abort_plugin_job`.
    Aborted,
}

/// Automatic retention policy selectable from the Plugin Manager UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RetentionPolicy {
    /// Delete runs older than 7 days.
    #[default]
    #[serde(rename = "7_days")]
    Days7,
    /// Delete runs older than 30 days.
    #[serde(rename = "30_days")]
    Days30,
    /// Never delete runs.
    #[serde(rename = "never")]
    Never,
}

/// Source determining the effective run-folder retention behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionSource {
    /// Overridden by a valid `AAP_JOB_RETENTION_DAYS` environment variable (>= 1).
    Env,
    /// Loaded from a valid `<app-data-dir>/run_retention.yaml` configuration file.
    Saved,
    /// Default 7-day policy (config file missing or uninitialized).
    Default,
    /// Automatic cleanup paused because `run_retention.yaml` is unreadable/corrupt without an env override.
    Paused,
}

/// Read status of `<app-data-dir>/run_retention.yaml` on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionConfigStatus {
    /// The setting was read.
    Ok,
    /// No setting is stored yet.
    Missing,
    /// The stored setting could not be read.
    Corrupt,
}

/// Current run-folder retention settings returned to the Plugin Manager UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionSettingsDto {
    /// Selected policy (`Some(Days7)` when missing, `Some(saved)` when ok, `None` when corrupt).
    pub policy: Option<RetentionPolicy>,
    /// Populated when `AAP_JOB_RETENTION_DAYS` holds a valid whole number of days >= 1.
    pub env_days: Option<u64>,
    /// Effective rule source (`"env"`, `"saved"`, `"default"`, or `"paused"`).
    pub source: RetentionSource,
    /// Status of `run_retention.yaml` on disk (`"ok"`, `"missing"`, or `"corrupt"`).
    pub config_status: RetentionConfigStatus,
}

/// Dry-run summary of unreferenced run folders eligible for manual deletion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCleanupPreviewDto {
    /// Number of run folders that would be deleted.
    pub candidate_count: usize,
    /// Total size of those folders in bytes.
    pub total_bytes: u64,
}

/// Outcome report of a manual unreferenced run-folder cleanup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCleanupReportDto {
    /// Number of folders successfully removed from disk.
    pub removed_count: usize,
    /// Total bytes freed across successfully removed folders.
    pub freed_bytes: u64,
    /// Number of folders that failed to delete for reasons other than `NotFound`.
    pub failed_count: usize,
}

impl JobStatusDto {
    /// `true` once the job can no longer change state on its own: it
    /// completed, failed or was aborted.
    ///
    /// # Purity
    /// Pure predicate.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobStatusDto::Completed { .. } | JobStatusDto::Failed { .. } | JobStatusDto::Aborted
        )
    }
}

/// Resolved plugin execution metadata discovered from manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PluginExecutionTarget {
    pub plugin_dir: PathBuf,
    pub entrypoint: String,
    pub runtime_type: String,
    pub timeout_seconds: u64,
}

/// What a cancellation is allowed to signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KillTarget {
    /// Signal only the process itself.
    Process,
    /// Signal the whole process group (the child is its leader).
    Group,
    /// Do not signal anything; the reason is logged.
    Refuse(&'static str),
}

/// What the supervisor's verdict means for the job record and the UI.
#[derive(Debug, Clone)]
pub(super) struct CompletionOutcome {
    /// New status of the job.
    pub status: JobStatusDto,
    /// Result to store on the job; `None` when supervision itself failed.
    pub result: Option<StandardJobResultDto>,
    /// Payload of the `plugin://completed` event.
    pub event: CompletionEvent,
}

/// Body of the `plugin://completed` event.
#[derive(Debug, Clone)]
pub(super) enum CompletionEvent {
    /// The plugin wrote a result (success or reported failure).
    Result(StandardJobResultDto),
    /// Supervision failed before a result existed.
    Failure(serde_json::Value),
}

/// Maps the supervisor's result to the job's final status, stored result and
/// completion event.
///
/// # Purity
/// Pure deterministic projection; zero I/O, zero locking, zero emission.
pub(super) fn resolve_completion_outcome(
    job_id: &str,
    res: Result<StandardJobResultDto, PluginError>,
) -> CompletionOutcome {
    match res {
        Ok(dto) => outcome_from_result(dto),
        Err(err) => outcome_from_supervision_error(job_id, &err),
    }
}

/// Final status for a result the plugin wrote: failed when it reported
/// `"failure"`, completed otherwise.
///
/// # Purity
/// Pure projection over `&StandardJobResultDto`.
fn status_from_result(dto: &StandardJobResultDto) -> JobStatusDto {
    if dto.status != "failure" {
        return JobStatusDto::Completed {
            execution_time_ms: dto.execution_time_ms,
        };
    }
    JobStatusDto::Failed {
        error: dto
            .error
            .clone()
            .unwrap_or_else(|| "Plugin reported execution failure".to_string()),
    }
}

/// Outcome when the plugin produced a result (success or reported failure).
///
/// # Purity
/// Pure constructor.
fn outcome_from_result(dto: StandardJobResultDto) -> CompletionOutcome {
    CompletionOutcome {
        status: status_from_result(&dto),
        result: Some(dto.clone()),
        event: CompletionEvent::Result(dto),
    }
}

/// Outcome when supervision failed before any result existed.
///
/// # Purity
/// Pure constructor.
fn outcome_from_supervision_error(job_id: &str, err: &PluginError) -> CompletionOutcome {
    let error = err.to_string();
    CompletionOutcome {
        status: JobStatusDto::Failed {
            error: error.clone(),
        },
        result: None,
        event: CompletionEvent::Failure(serde_json::json!({
            "job_id": job_id,
            "status": "failure",
            "error": error,
        })),
    }
}

/// The registered bundle of `plugin_id`, only when the plugin is enabled.
///
/// # Purity
/// Pure deterministic lookup over `&PluginRegistry`.
fn enabled_bundle<'a>(
    plugin_id: &str,
    registry: &'a PluginRegistry,
) -> Result<&'a PluginBundle, PluginError> {
    registry
        .plugins
        .get(plugin_id)
        .filter(|bundle| bundle.enabled)
        .ok_or_else(|| PluginError::PluginUnavailable(plugin_id.to_string()))
}

/// Verifies plugin eligibility and extracts its [`PluginExecutionTarget`]
/// metadata from the registry.
///
/// # Purity
/// Pure deterministic projection over `&PluginRegistry`; zero I/O, zero mutation.
pub(super) fn extract_execution_target(
    plugin_id: &str,
    registry: &PluginRegistry,
) -> Result<PluginExecutionTarget, PluginError> {
    let bundle = enabled_bundle(plugin_id, registry)?;
    Ok(PluginExecutionTarget {
        plugin_dir: bundle.install_path.clone(),
        entrypoint: bundle.manifest.runtime.entrypoint.clone(),
        runtime_type: bundle.manifest.runtime.runtime_type.clone(),
        timeout_seconds: bundle
            .manifest
            .execution
            .as_ref()
            .map(|e| e.timeout_seconds)
            .unwrap_or(60),
    })
}

/// Resolves the effective parameter map for a plugin execution in three precedence layers:
/// 1. Schema `default` values declared in `plugin.yaml` (`parameters_raw`),
/// 2. User-persisted custom defaults from `plugin_state.yaml` (`custom_parameters`),
/// 3. Explicit per-run `overrides` supplied by the caller.
///
/// # Purity
/// Pure deterministic merge over borrowed JSON/map references; zero I/O, zero mutation.
///
/// # Complexity
/// Time and Space: `O(p + c + o)` across `p` declared schema parameters, `c` custom defaults,
/// and `o` explicit overrides.
pub(crate) fn resolve_effective_parameters(
    parameters_raw: &serde_json::Value,
    custom_parameters: &serde_json::Value,
    overrides: &HashMap<String, serde_json::Value>,
) -> HashMap<String, serde_json::Value> {
    let schema_defaults = extract_parameters_slice(parameters_raw)
        .into_iter()
        .flatten()
        .filter_map(|param_def| {
            let name = param_def.get("name").and_then(|v| v.as_str())?;
            let default_val = param_def.get("default").filter(|v| !v.is_null())?;
            Some((name.to_string(), default_val.clone()))
        });

    let custom_defaults = custom_parameters
        .as_object()
        .into_iter()
        .flat_map(|obj| obj.iter())
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()));

    let explicit_overrides = overrides
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()));

    schema_defaults
        .chain(custom_defaults)
        .chain(explicit_overrides)
        .collect()
}

/// Constructs the `ExecutionPayload` struct for a given job request.
///
/// Caller is responsible for serializing and writing the result to disk.
///
/// # Purity
/// Pure deterministic transformation over borrowed inputs; zero I/O, zero side effects.
pub(super) fn build_execution_payload(
    job_id: &str,
    output_dir: &Path,
    req: &StartJobRequestDto,
) -> Result<ExecutionPayload, PluginError> {
    let target = ExecutionTarget {
        granularity: "single_image".to_string(),
        image_path: req.target_image_path.clone(),
        mime_type: req.mime_type.clone(),
        metadata: req.metadata.clone(),
    };

    Ok(ExecutionPayload {
        execution_id: job_id.to_string(),
        session_id: req.session_id.clone(),
        output_dir: output_dir.to_string_lossy().into_owned(),
        target,
        aoi: req.aoi.clone(),
        parameters: req.parameters.clone(),
    })
}
