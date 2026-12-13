//! # Domain 3 (Imperative Shell): Subprocess Supervision & Result Sandbox Validation
//!
//! Async stdout/stderr draining, throttled progress streaming, timeout
//! enforcement, and post-exit `result.yaml` + artifact sandbox verification.

use std::path::{Path, PathBuf};

use super::job_control::emit_job_progress;
use super::parsing_and_guards::{parse_progress_line, parse_result_yaml, should_emit_progress};
use super::process_runner::kill_process_tree;
use super::types_and_gating::{JobProgress, JobStatusDto};
use super::ActiveJobTracker;
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::StandardJobResultDto;

/// Supervises an already-spawned child process to completion while streaming progress events.
///
/// # Purity
/// Impure async subprocess supervision: drains stdout/stderr pipes, reads the
/// monotonic clock (`Instant::now()`), mutates `jobs_tracker` under async write
/// locks, emits IPC progress events when `app` is `Some`, enforces timeouts via
/// `kill_process_tree`, and offloads [`read_and_validate_result`] onto
/// `tokio::task::spawn_blocking`.
pub(super) async fn supervise_execution(
    child: tokio::process::Child,
    job_id: String,
    result_path: PathBuf,
    output_dir: PathBuf,
    timeout_secs: u64,
    app: Option<tauri::AppHandle>,
    jobs_tracker: std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
) -> Result<StandardJobResultDto, PluginError> {
    supervise_execution_with_emitter(
        child,
        job_id,
        result_path,
        output_dir,
        timeout_secs,
        jobs_tracker,
        move |progress| {
            if let Some(ref handle) = app {
                emit_job_progress(handle, progress).ok();
            }
        },
    )
    .await
}

/// Supervises an already-spawned child process using a caller-supplied progress
/// sink so tests can observe emitted progress events without a Tauri `AppHandle`.
///
/// # Purity
/// Impure async subprocess supervision with injectable progress callback.
pub(super) async fn supervise_execution_with_emitter<F>(
    mut child: tokio::process::Child,
    job_id: String,
    result_path: PathBuf,
    output_dir: PathBuf,
    timeout_secs: u64,
    jobs_tracker: std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
    mut on_progress: F,
) -> Result<StandardJobResultDto, PluginError>
where
    F: FnMut(&JobProgress) + Send,
{
    use tokio::time::{timeout, Duration};

    let child_pid = child.id();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| PluginError::SpawnFailed("Failed to capture stdout pipe".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| PluginError::SpawnFailed("Failed to capture stderr pipe".into()))?;

    // Drain stderr in background to prevent buffer deadlock
    let stderr_handle = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut reader = tokio::io::BufReader::new(stderr);
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let supervise_fut = async {
        stream_stdout_progress(stdout, &job_id, &jobs_tracker, &mut on_progress).await;
        child.wait().await
    };

    match timeout(Duration::from_secs(timeout_secs), supervise_fut).await {
        Err(_) => Err(abort_timed_out(&mut child, child_pid, &stderr_handle, timeout_secs).await),
        Ok(Err(io_err)) => {
            stderr_handle.abort();
            Err(PluginError::Io(io_err.to_string()))
        }
        Ok(Ok(status)) => collect_result(status, stderr_handle, result_path, output_dir).await,
    }
}

/// Throttle window for progress updates: a chatty plugin writing many
/// `PROGRESS:` lines per second must not flood the shared jobs_tracker
/// write-lock or the Tauri IPC channel.
const PROGRESS_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

/// Reads the plugin's stdout until it closes; every `PROGRESS:` line that
/// passes the throttle updates the job's `Running` status and reaches `on_progress`.
///
/// # Purity
/// Impure async I/O: reads the pipe, the monotonic clock and the tracker lock.
async fn stream_stdout_progress<F>(
    stdout: tokio::process::ChildStdout,
    job_id: &str,
    jobs_tracker: &std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
    on_progress: &mut F,
) where
    F: FnMut(&JobProgress),
{
    use tokio::io::AsyncBufReadExt;

    let mut lines = tokio::io::BufReader::new(stdout).lines();
    let mut last_emitted: Option<(u8, String, std::time::Instant)> = None;
    while let Ok(Some(line)) = lines.next_line().await {
        let Some(progress) = parse_progress_line(&line) else {
            continue;
        };
        let now = std::time::Instant::now();
        let last = last_emitted
            .as_ref()
            .map(|(pct, stage, at)| (*pct, stage.as_str(), *at));
        if !should_emit_progress(last, &progress, now, PROGRESS_MIN_INTERVAL) {
            continue;
        }
        record_progress(jobs_tracker, job_id, &progress).await;
        on_progress(&progress);
        last_emitted = Some((progress.percent, progress.stage.clone(), now));
    }
}

/// Stores `progress` as the job's `Running` status, if the job is still tracked.
async fn record_progress(
    jobs_tracker: &std::sync::Arc<tokio::sync::RwLock<ActiveJobTracker>>,
    job_id: &str,
    progress: &JobProgress,
) {
    if let Some(record) = jobs_tracker.write().await.jobs.get_mut(job_id) {
        record.status = JobStatusDto::Running {
            progress_pct: progress.percent,
            stage: progress.stage.clone(),
        };
    }
}

/// Kills a plugin that outlived its timeout and returns the error to report.
///
/// The process group is killed while the child is still unreaped, so
/// `/proc/<pid>/stat` retains its pgrp and grandchild workers are terminated
/// cleanly before `wait()`.
async fn abort_timed_out(
    child: &mut tokio::process::Child,
    child_pid: Option<u32>,
    stderr_handle: &tokio::task::JoinHandle<String>,
    timeout_secs: u64,
) -> PluginError {
    if let Some(pid) = child_pid {
        let _ = tokio::task::spawn_blocking(move || kill_process_tree(pid)).await;
    }
    let _ = child.kill().await;
    stderr_handle.abort();
    PluginError::Timeout(timeout_secs)
}

/// Turns a finished child into the job result.
///
/// A plugin may write a structured failure `result.yaml` before exiting
/// non-zero, so a result file is read whenever it exists. Without one, a failed
/// exit becomes an error carrying the plugin's stderr. File checks and YAML
/// parsing run on the blocking pool.
async fn collect_result(
    status: std::process::ExitStatus,
    stderr_handle: tokio::task::JoinHandle<String>,
    result_path: PathBuf,
    output_dir: PathBuf,
) -> Result<StandardJobResultDto, PluginError> {
    let stderr_output = stderr_handle.await.unwrap_or_default();
    let has_result_file = tokio::fs::try_exists(&result_path).await.unwrap_or(false);
    if !(status.success() || has_result_file) {
        return Err(PluginError::SpawnFailed(format!(
            "Plugin process failed with status {}. Stderr: {}",
            status,
            stderr_output.trim()
        )));
    }

    tokio::task::spawn_blocking(move || read_and_validate_result(&result_path, &output_dir))
        .await
        .map_err(|e| PluginError::Io(format!("Result validation task failed: {}", e)))?
}

/// Validates that a single artifact exists on disk and resides strictly inside `output_dir`.
///
/// # Purity
/// Impure filesystem I/O: checks `exists()` and canonicalizes paths to enforce
/// sandbox containment.
fn verify_artifact_sandbox(
    output_dir: &Path,
    key: &str,
    file_path: &str,
) -> Result<(), PluginError> {
    let fp = Path::new(file_path);
    if !fp.exists() {
        return Err(PluginError::ArtifactMissing(format!(
            "Artifact '{}' file not found at: {:?}",
            key, fp
        )));
    }

    let (Ok(canonical_dir), Ok(canonical_art)) = (output_dir.canonicalize(), fp.canonicalize())
    else {
        return Err(PluginError::SecurityViolation(format!(
            "Failed to verify sandbox canonical boundaries for artifact '{}': {:?}",
            key, fp
        )));
    };

    if canonical_art.starts_with(&canonical_dir) {
        Ok(())
    } else {
        Err(PluginError::SecurityViolation(format!(
            "Artifact '{}' escapes sandboxed output directory: {:?}",
            key, fp
        )))
    }
}

/// Reads the plugin output file and validates it against the execution result schema.
///
/// # Purity
/// Impure filesystem I/O: reads `result_path` from disk, delegates pure
/// YAML parsing to [`parse_result_yaml`], and validates artifact paths on disk
/// via [`verify_artifact_sandbox`].
pub(super) fn read_and_validate_result(
    result_path: &Path,
    output_dir: &Path,
) -> Result<StandardJobResultDto, PluginError> {
    if !result_path.exists() {
        return Err(PluginError::ArtifactMissing(format!(
            "Result file not found: {:?}",
            result_path
        )));
    }

    let raw = std::fs::read_to_string(result_path)?;
    let dto = parse_result_yaml(&raw, result_path, output_dir)?;

    for (key, artifact) in &dto.artifacts {
        verify_artifact_sandbox(output_dir, key, &artifact.file_path)?;
    }

    Ok(dto)
}
