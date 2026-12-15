//! # Domain 3 (Imperative Shell): Plugin Run Folder Location, Retention & Sweep
//!
//! Owns where plugin run folders and `<app-data-dir>/run_retention.yaml` live,
//! performs the startup sweep, and executes dry-run previews and manual cleanup
//! of unreferenced run folders. Run folders are created under
//! `<app-data-dir>/plugin_runs/` (set once by [`init_job_root`] in `run()`),
//! not the OS temp folder, so the artifact paths stored with published results
//! survive a reboot or a temp cleaner.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use super::job_retention::{
    parse_env_retention_days, parse_retention_config_yaml, plan_job_sweep, protected_job_dirs,
    referenced_job_dirs, resolve_startup_sweep_duration, serialize_retention_config_yaml,
    JobDirEntry, LoadedRetentionConfig, JOB_RETENTION_ENV,
};
use super::types_and_gating::{RetentionPolicy, RunCleanupPreviewDto, RunCleanupReportDto};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store::ResultStore;

static JOB_ROOT: OnceLock<PathBuf> = OnceLock::new();
static RETENTION_CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Sets the folder new plugin runs are created in. The first call wins.
pub fn init_job_root(path: PathBuf) {
    let _ = std::fs::create_dir_all(&path);
    let _ = JOB_ROOT.set(path);
}

/// Folder new plugin runs are created in: the root set by [`init_job_root`],
/// or the OS temp folder when none was set (tests, headless callers).
pub(crate) fn job_root() -> PathBuf {
    JOB_ROOT.get().cloned().unwrap_or_else(std::env::temp_dir)
}

/// Sets the path to `<app-data-dir>/run_retention.yaml`. The first call wins.
pub fn init_retention_config_path(path: PathBuf) {
    let _ = RETENTION_CONFIG_PATH.set(path);
}

/// Returns the configured `run_retention.yaml` path, or `None` when uninitialized
/// (tests and headless callers — never falls back to the OS temp folder).
pub(crate) fn retention_config_path() -> Option<PathBuf> {
    RETENTION_CONFIG_PATH.get().cloned()
}

/// Roots scanned for `exec_<date>_*` run folders on startup and manual cleanup.
pub(crate) fn default_cleanup_roots() -> Vec<PathBuf> {
    vec![job_root(), std::env::temp_dir()]
}

fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Reads and parses `run_retention.yaml` from `path`.
///
/// Returns [`LoadedRetentionConfig::Missing`] when `path` is `None` or the file
/// does not exist, and [`LoadedRetentionConfig::Corrupt`] on any other read or
/// YAML validation failure.
pub(crate) fn read_retention_config(path: Option<&Path>) -> LoadedRetentionConfig {
    let Some(path) = path else {
        return LoadedRetentionConfig::Missing;
    };
    match std::fs::read_to_string(path) {
        Ok(raw) => match parse_retention_config_yaml(&raw) {
            Ok(policy) => LoadedRetentionConfig::Valid(policy),
            Err(err) => LoadedRetentionConfig::Corrupt(err),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => LoadedRetentionConfig::Missing,
        Err(err) => LoadedRetentionConfig::Corrupt(format!(
            "Failed to read retention configuration at '{}': {err}",
            path.display()
        )),
    }
}

/// Atomically writes `policy` to `run_retention.yaml`, overwriting any missing
/// or corrupt file. Refuses with `STATE_ERROR` when `path` is `None`.
pub(crate) fn write_retention_config(
    path: Option<&Path>,
    policy: RetentionPolicy,
) -> Result<(), CommandError> {
    let Some(target) = path else {
        return Err(CommandError {
            code: "STATE_ERROR".to_string(),
            message: "Retention configuration path is not initialized".to_string(),
        });
    };

    let content = serialize_retention_config_yaml(policy).map_err(|err| CommandError {
        code: "SERIALIZATION_ERROR".to_string(),
        message: err,
    })?;

    let parent = target.parent().ok_or_else(|| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!(
            "Retention configuration path '{}' has no parent directory",
            target.display()
        ),
    })?;
    std::fs::create_dir_all(parent).map_err(|err| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!(
            "Failed to create retention configuration directory '{}': {err}",
            parent.display()
        ),
    })?;

    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|err| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Failed to create temporary retention config file: {err}"),
    })?;
    temp.write_all(content.as_bytes())
        .map_err(|err| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!("Failed to write temporary retention config file: {err}"),
        })?;
    temp.flush().map_err(|err| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Failed to flush temporary retention config file: {err}"),
    })?;
    temp.persist(target).map_err(|err| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!(
            "Failed to persist retention configuration to '{}': {}",
            target.display(),
            err.error
        ),
    })?;

    Ok(())
}

/// Lists the immediate sub-folders of `root` with their age.
fn list_entries(root: &Path, now: SystemTime) -> Vec<JobDirEntry> {
    let Ok(read_dir) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    read_dir
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some(JobDirEntry {
                path: canonical(&entry.path()),
                age: now.duration_since(modified).unwrap_or(Duration::ZERO),
            })
        })
        .collect()
}

/// Artifact maps of every stored plugin result, or `None` when the store
/// cannot be locked or read. The lock is released before returning.
///
/// # Purity
/// Impure: reads [`ResultStore`] synchronously via Diesel ORM.
fn stored_artifacts(store: &ResultStore) -> Option<Vec<serde_json::Value>> {
    store.all_artifacts().ok()
}

/// Deletes run folders under `roots` that are older than `retention` and not
/// referenced by any stored plugin result. Returns how many were removed.
///
/// `roots` normally holds the app-data run folder and the OS temp folder,
/// where runs were written before they moved; only `exec_<date>_…` folders
/// are ever considered.
pub fn sweep_stale_job_dirs(store: &ResultStore, roots: &[PathBuf], retention: Duration) -> usize {
    // Without the references nothing can be deleted safely.
    let Some(artifacts) = stored_artifacts(store) else {
        return 0;
    };
    let referenced: HashSet<PathBuf> = referenced_job_dirs(&artifacts)
        .iter()
        .map(|dir| canonical(dir))
        .collect();

    let entries = collect_unique_entries(roots);

    plan_job_sweep(&entries, &referenced, retention)
        .into_iter()
        .filter(|dir| std::fs::remove_dir_all(dir).is_ok())
        .count()
}

/// Runs the startup sweep using the persisted `run_retention.yaml` policy and
/// optional `AAP_JOB_RETENTION_DAYS` override.
///
/// Skips sweeping (returns `0`) when policy is `Never` or when the config file
/// is corrupt and no valid env override is set.
pub fn sweep_startup_job_dirs(
    store: &ResultStore,
    roots: &[PathBuf],
    config_path: Option<&Path>,
    env_raw: Option<&str>,
) -> usize {
    if let Some(raw) = env_raw.filter(|s| !s.trim().is_empty()) {
        if parse_env_retention_days(Some(raw)).is_none() {
            eprintln!("warning: ignoring invalid {JOB_RETENTION_ENV} value {raw:?}");
        }
    }

    let loaded = read_retention_config(config_path);
    if let LoadedRetentionConfig::Corrupt(ref err) = loaded {
        eprintln!("warning: cannot read run_retention.yaml; skipping automatic run sweep: {err}");
    }

    match resolve_startup_sweep_duration(&loaded, env_raw) {
        Some(duration) => sweep_stale_job_dirs(store, roots, duration),
        None => 0,
    }
}

/// Collects every `output_dir` currently recorded in `ActiveJobTracker`
/// (including completed-but-unpublished runs from this app session).
pub(crate) async fn collect_tracker_output_dirs(state: &crate::AppState) -> Vec<PathBuf> {
    let tracker = state.jobs.read().await;
    tracker
        .jobs
        .values()
        .filter_map(|record| record.output_dir.clone())
        .collect()
}

fn collect_unique_entries(roots: &[PathBuf]) -> Vec<JobDirEntry> {
    let now = SystemTime::now();
    // One root per canonical path, so a folder reachable twice is listed once.
    let unique_roots: BTreeMap<PathBuf, &PathBuf> =
        roots.iter().map(|root| (canonical(root), root)).collect();
    unique_roots
        .values()
        .flat_map(|root| list_entries(root, now))
        .collect()
}

fn dir_size_bytes(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

fn plan_unreferenced_cleanup(
    store: &ResultStore,
    roots: &[PathBuf],
    tracker_output_dirs: &[PathBuf],
    min_age: Duration,
) -> Result<Vec<PathBuf>, CommandError> {
    let artifacts = store.all_artifacts().map_err(|err| CommandError {
        code: "DB_ERROR".to_string(),
        message: format!("Failed to read stored plugin artifacts: {err}"),
    })?;
    let protected: HashSet<PathBuf> = protected_job_dirs(&artifacts, tracker_output_dirs)
        .into_iter()
        .map(|dir| canonical(&dir))
        .collect();
    let entries = collect_unique_entries(roots);
    Ok(plan_job_sweep(&entries, &protected, min_age))
}

/// Computes a dry-run preview of unreferenced run folders eligible for cleanup.
pub(crate) fn preview_unreferenced_cleanup(
    store: &ResultStore,
    roots: &[PathBuf],
    tracker_output_dirs: &[PathBuf],
    min_age: Duration,
) -> Result<RunCleanupPreviewDto, CommandError> {
    let planned = plan_unreferenced_cleanup(store, roots, tracker_output_dirs, min_age)?;
    let total_bytes = planned.iter().map(|dir| dir_size_bytes(dir)).sum();
    Ok(RunCleanupPreviewDto {
        candidate_count: planned.len(),
        total_bytes,
    })
}

/// Removes `planned` directories, skipping entries that already disappeared
/// (`NotFound`) and recording other failures in `failed_count`.
pub(crate) fn remove_planned_dirs(planned: &[PathBuf]) -> RunCleanupReportDto {
    planned.iter().map(|dir| remove_planned_dir(dir)).fold(
        RunCleanupReportDto {
            removed_count: 0,
            freed_bytes: 0,
            failed_count: 0,
        },
        |report, outcome| match outcome {
            RemoveOutcome::Removed(bytes) => RunCleanupReportDto {
                removed_count: report.removed_count + 1,
                freed_bytes: report.freed_bytes + bytes,
                ..report
            },
            RemoveOutcome::Gone => report,
            RemoveOutcome::Failed => RunCleanupReportDto {
                failed_count: report.failed_count + 1,
                ..report
            },
        },
    )
}

/// What happened to one planned run folder.
enum RemoveOutcome {
    /// Deleted; carries the bytes it held.
    Removed(u64),
    /// Already gone (`NotFound`), so nothing to count.
    Gone,
    /// Could not be deleted (for example a file still in use on Windows).
    Failed,
}

/// Deletes one run folder and classifies the result.
///
/// # Purity
/// Impure blocking file-system call; run it on the blocking pool.
fn remove_planned_dir(dir: &Path) -> RemoveOutcome {
    if !dir.exists() {
        return RemoveOutcome::Gone;
    }
    let bytes = dir_size_bytes(dir);
    match std::fs::remove_dir_all(dir) {
        Ok(()) => RemoveOutcome::Removed(bytes),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => RemoveOutcome::Gone,
        Err(_) => RemoveOutcome::Failed,
    }
}

/// Plans and executes manual cleanup of unreferenced run folders.
pub(crate) fn execute_unreferenced_cleanup(
    store: &ResultStore,
    roots: &[PathBuf],
    tracker_output_dirs: &[PathBuf],
    min_age: Duration,
) -> Result<RunCleanupReportDto, CommandError> {
    let planned = plan_unreferenced_cleanup(store, roots, tracker_output_dirs, min_age)?;
    Ok(remove_planned_dirs(&planned))
}
