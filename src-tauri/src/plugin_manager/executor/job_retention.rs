//! # Domain 3 (Pure Core): Plugin Run Folder Retention
//!
//! Decides which plugin run folders a startup sweep may delete. Every job
//! writes into its own `exec_<YYYYMMDD>_<id>_*` folder; failed and aborted
//! runs are removed at once, but successful runs are kept because published
//! results point at their artifacts (`plugin_image_result.artifacts`, read by
//! Modules 10 and 11). A folder is deleted only when it is older than the
//! retention period **and** no stored result references a file inside it.
//! The period is 7 days unless `AAP_JOB_RETENTION_DAYS` sets another one.
//!
//! ## Purity Boundary
//!
//! Strictly pure: the shell ([`super::job_sweep_io`]) lists folders, reads
//! their ages and the stored artifacts, and performs the deletions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

/// Seconds in one day, the unit of the retention setting.
const SECONDS_PER_DAY: u64 = 86_400;

/// Days an unreferenced run folder is kept by default. A compromise between
/// the disk a run uses (about 10 MB for a full-size photo) and keeping recent
/// runs around to inspect while debugging.
const DEFAULT_RETENTION_DAYS: u64 = 7;

/// How long an unreferenced run folder is kept before the sweep removes it.
pub(crate) const JOB_RETENTION: Duration =
    Duration::from_secs(DEFAULT_RETENTION_DAYS * SECONDS_PER_DAY);

/// Environment variable that overrides [`JOB_RETENTION`], in whole days.
pub(crate) const JOB_RETENTION_ENV: &str = "AAP_JOB_RETENTION_DAYS";

/// Retention period for a raw `AAP_JOB_RETENTION_DAYS` value.
///
/// A whole number of days of at least 1 sets the period; a missing, empty,
/// zero, negative or non-numeric value keeps [`JOB_RETENTION`], so a typo can
/// never make the sweep delete everything unreferenced right away.
///
/// # Purity
/// Pure deterministic parse; the shell reads the environment.
pub(crate) fn retention_from_setting(raw: Option<&str>) -> Duration {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|days| *days >= 1)
        .and_then(|days| days.checked_mul(SECONDS_PER_DAY))
        .map_or(JOB_RETENTION, Duration::from_secs)
}

/// One candidate folder as seen by the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobDirEntry {
    /// Absolute, canonical folder path.
    pub path: PathBuf,
    /// Time since the folder was last modified.
    pub age: Duration,
}

/// Whether `name` is a run folder created by the executor:
/// `exec_` followed by an 8-digit date and `_` (see `generate_job_id`).
pub(crate) fn is_job_dir_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("exec_") else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes.len() > 9 && bytes[..8].iter().all(u8::is_ascii_digit) && bytes[8] == b'_'
}

/// Whether `path` is a run folder, judged by its own name.
fn is_run_folder(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_job_dir_name)
}

/// The run folder an artifact file belongs to: the nearest enclosing folder
/// named like a run folder, so an artifact written to a sub-folder still
/// protects the whole run. Falls back to the file's own folder when none of
/// its ancestors is a run folder.
fn run_folder_of(file: &Path) -> Option<PathBuf> {
    let parent = file.parent()?;
    let run = parent.ancestors().find(|dir| is_run_folder(dir));
    Some(run.unwrap_or(parent).to_path_buf())
}

/// Run folders that hold at least one artifact of a stored result: the run
/// folder of every `file_path` in every `artifacts` object.
pub(crate) fn referenced_job_dirs(artifacts: &[Value]) -> HashSet<PathBuf> {
    artifacts
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|map| map.values())
        .filter_map(|artifact| artifact.get("file_path").and_then(Value::as_str))
        .filter_map(|path| run_folder_of(Path::new(path)))
        .collect()
}

/// The folders to delete: run folders older than `retention` that no stored
/// result references, in input order.
pub(crate) fn plan_job_sweep(
    entries: &[JobDirEntry],
    referenced: &HashSet<PathBuf>,
    retention: Duration,
) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|entry| is_run_folder(&entry.path))
        .filter(|entry| entry.age >= retention)
        .filter(|entry| !referenced.contains(&entry.path))
        .map(|entry| entry.path.clone())
        .collect()
}
