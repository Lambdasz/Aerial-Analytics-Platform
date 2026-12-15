//! # Domain 3 (Pure Core): Plugin Run Folder Retention
//!
//! Decides which plugin run folders a startup sweep or manual cleanup may
//! delete. Every job writes into its own `exec_<YYYYMMDD>_<id>_*` folder;
//! failed and aborted runs are removed at once, while successful runs are kept
//! because published results point at their artifacts
//! (`plugin_image_result.artifacts`, read by Modules 10 and 11).
//!
//! Automatic retention uses the user's persisted policy (`7_days`, `30_days`,
//! or `never`) in `<app-data-dir>/run_retention.yaml`, overridable by
//! `AAP_JOB_RETENTION_DAYS`. Manual cleanup protects both DB-referenced
//! folders and every run folder currently held in `ActiveJobTracker`, plus a
//! 15-second minimum age guard (`MANUAL_CLEANUP_MIN_AGE`).
//!
//! ## Purity Boundary
//!
//! Strictly pure: the shell ([`super::job_sweep_io`]) reads/writes config,
//! lists folders, reads their ages and stored artifacts, and performs the
//! deletions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types_and_gating::{
    RetentionConfigStatus, RetentionPolicy, RetentionSettingsDto, RetentionSource,
};

/// Seconds in one day, the unit of the retention setting.
const SECONDS_PER_DAY: u64 = 86_400;

/// Days an unreferenced run folder is kept by default. A compromise between
/// the disk a run uses (about 10 MB for a full-size photo) and keeping recent
/// runs around to inspect while debugging.
const DEFAULT_RETENTION_DAYS: u64 = 7;

/// Extended automatic retention option (30 days).
const RETENTION_30_DAYS: u64 = 30;

/// Current YAML schema version for `run_retention.yaml`.
const RETENTION_CONFIG_SCHEMA_VERSION: u32 = 1;

/// How long an unreferenced run folder is kept before the default sweep removes it.
pub(crate) const JOB_RETENTION: Duration =
    Duration::from_secs(DEFAULT_RETENTION_DAYS * SECONDS_PER_DAY);

/// Minimum age before manual cleanup removes an unreferenced run folder.
///
/// Closes the brief window between `prepare_sandbox_payload` creating the
/// folder on disk and `register_job` recording it in `ActiveJobTracker` after
/// executable resolution / process spawn (including Windows AV scan delays),
/// while staying short enough for close-and-reopen demos.
pub(crate) const MANUAL_CLEANUP_MIN_AGE: Duration = Duration::from_secs(15);

/// Environment variable that overrides the saved retention policy, in whole days.
pub(crate) const JOB_RETENTION_ENV: &str = "AAP_JOB_RETENTION_DAYS";

/// Pure representation of reading `<app-data-dir>/run_retention.yaml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoadedRetentionConfig {
    Missing,
    Valid(RetentionPolicy),
    Corrupt(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetentionConfigFile {
    schema_version: u32,
    policy: RetentionPolicy,
}

/// Parses a raw `AAP_JOB_RETENTION_DAYS` value into a valid day count (`>= 1`).
///
/// Invalid, empty, zero, negative, non-numeric, or overflowing values return
/// `None` so they are ignored rather than forcing 7 days over a saved policy.
///
/// # Purity
/// Pure deterministic parse; the shell reads the environment.
pub(crate) fn parse_env_retention_days(raw: Option<&str>) -> Option<u64> {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|days| *days >= 1)
        .filter(|days| days.checked_mul(SECONDS_PER_DAY).is_some())
}

/// Parses `run_retention.yaml` text into a [`RetentionPolicy`].
///
/// Rejects empty files, unknown fields, `schema_version != 1`, and unknown
/// policy strings.
///
/// # Purity
/// Pure deterministic parse; zero I/O.
pub(crate) fn parse_retention_config_yaml(raw: &str) -> Result<RetentionPolicy, String> {
    if raw.trim().is_empty() {
        return Err("Retention configuration file is empty".to_string());
    }
    let parsed: RetentionConfigFile = serde_yaml::from_str(raw)
        .map_err(|err| format!("Invalid retention configuration YAML: {err}"))?;
    if parsed.schema_version != RETENTION_CONFIG_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported retention configuration schema_version: {} (expected {})",
            parsed.schema_version, RETENTION_CONFIG_SCHEMA_VERSION
        ));
    }
    Ok(parsed.policy)
}

/// Serializes a [`RetentionPolicy`] to canonical `run_retention.yaml` content.
///
/// # Purity
/// Pure deterministic serialization; zero I/O.
pub(crate) fn serialize_retention_config_yaml(policy: RetentionPolicy) -> Result<String, String> {
    let doc = RetentionConfigFile {
        schema_version: RETENTION_CONFIG_SCHEMA_VERSION,
        policy,
    };
    serde_yaml::to_string(&doc)
        .map_err(|err| format!("Failed to serialize retention configuration: {err}"))
}

/// Resolves the UI-facing [`RetentionSettingsDto`] from disk state and env override.
///
/// # Purity
/// Pure deterministic projection; zero I/O or env access.
pub(crate) fn resolve_retention_settings(
    loaded: &LoadedRetentionConfig,
    env_raw: Option<&str>,
) -> RetentionSettingsDto {
    let env_days = parse_env_retention_days(env_raw);
    let (policy, config_status) = match loaded {
        LoadedRetentionConfig::Missing => {
            (Some(RetentionPolicy::Days7), RetentionConfigStatus::Missing)
        }
        LoadedRetentionConfig::Valid(saved) => (Some(*saved), RetentionConfigStatus::Ok),
        LoadedRetentionConfig::Corrupt(_) => (None, RetentionConfigStatus::Corrupt),
    };
    let source = if env_days.is_some() {
        RetentionSource::Env
    } else {
        match loaded {
            LoadedRetentionConfig::Missing => RetentionSource::Default,
            LoadedRetentionConfig::Valid(_) => RetentionSource::Saved,
            LoadedRetentionConfig::Corrupt(_) => RetentionSource::Paused,
        }
    };
    RetentionSettingsDto {
        policy,
        env_days,
        source,
        config_status,
    }
}

/// Resolves the minimum age required for automatic startup sweep deletion,
/// or `None` when automatic sweeping must be skipped (`Never` or `Corrupt`
/// without a valid env override).
///
/// # Purity
/// Pure deterministic projection; zero I/O or env access.
pub(crate) fn resolve_startup_sweep_duration(
    loaded: &LoadedRetentionConfig,
    env_raw: Option<&str>,
) -> Option<Duration> {
    if let Some(days) = parse_env_retention_days(env_raw) {
        return Some(Duration::from_secs(days * SECONDS_PER_DAY));
    }
    match loaded {
        LoadedRetentionConfig::Missing | LoadedRetentionConfig::Valid(RetentionPolicy::Days7) => {
            Some(JOB_RETENTION)
        }
        LoadedRetentionConfig::Valid(RetentionPolicy::Days30) => {
            Some(Duration::from_secs(RETENTION_30_DAYS * SECONDS_PER_DAY))
        }
        LoadedRetentionConfig::Valid(RetentionPolicy::Never)
        | LoadedRetentionConfig::Corrupt(_) => None,
    }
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

/// Union of run folders referenced by stored DB results and every `output_dir`
/// currently tracked in `ActiveJobTracker` (including `Completed` unpublished
/// jobs still held in memory).
///
/// # Purity
/// Pure set union; zero I/O.
pub(crate) fn protected_job_dirs(
    stored_artifacts: &[Value],
    tracker_output_dirs: &[PathBuf],
) -> HashSet<PathBuf> {
    let tracked = tracker_output_dirs.iter().map(|dir| {
        dir.ancestors()
            .find(|ancestor| is_run_folder(ancestor))
            .unwrap_or(dir)
            .to_path_buf()
    });
    referenced_job_dirs(stored_artifacts)
        .into_iter()
        .chain(tracked)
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
