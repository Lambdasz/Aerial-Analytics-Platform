//! # Domain 3 (Pure Core): Plugin Run Folder Retention
//!
//! Decides which plugin run folders a startup sweep may delete. Every job
//! writes into its own `exec_<YYYYMMDD>_<id>_*` folder; failed and aborted
//! runs are removed at once, but successful runs are kept because published
//! results point at their artifacts (`plugin_image_result.artifacts`, read by
//! Modules 10 and 11). A folder is deleted only when it is older than the
//! retention period **and** no stored result references a file inside it.
//!
//! ## Purity Boundary
//!
//! Strictly pure: the shell ([`super::job_sweep_io`]) lists folders, reads
//! their ages and the stored artifacts, and performs the deletions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

/// How long an unreferenced run folder is kept before the sweep removes it.
pub(crate) const JOB_RETENTION: Duration = Duration::from_secs(7 * 24 * 60 * 60);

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

/// Folders that hold at least one artifact of a stored result: the parent of
/// every `file_path` in every `artifacts` object.
pub(crate) fn referenced_job_dirs(artifacts: &[Value]) -> HashSet<PathBuf> {
    artifacts
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|map| map.values())
        .filter_map(|artifact| artifact.get("file_path").and_then(Value::as_str))
        .filter_map(|path| Path::new(path).parent().map(Path::to_path_buf))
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
        .filter(|entry| {
            entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_job_dir_name)
        })
        .filter(|entry| entry.age >= retention)
        .filter(|entry| !referenced.contains(&entry.path))
        .map(|entry| entry.path.clone())
        .collect()
}
