//! # Domain 3 (Pure Core): Progress Parsing, Kill Guards & Result Parsing
//!
//! Pure functional core for stdout progress line parsing and throttling,
//! cancellation kill-target guards, and YAML result/artifact parsing.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, RNG,
//! process signaling, or app state access.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::types_and_gating::{JobProgress, KillTarget};
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{StandardJobResultDto, VerifiedArtifactDto};

/// Extracts a `JobProgress` update from a single line of plugin stdout.
///
/// Plugins signal progress by writing flow-YAML or JSON to stdout:
/// ```text
/// PROGRESS: {job_id: "exec_...", percent: 45, stage: "evaluating_index"}
/// ```
///
/// # Purity
/// Pure string parsing; zero I/O, zero side effects.
pub(super) fn parse_progress_line(line: &str) -> Option<JobProgress> {
    let trimmed = line.trim();
    let yaml_slice = trimmed
        .strip_prefix("PROGRESS:")
        .or_else(|| trimmed.strip_prefix("progress:"))?;
    serde_yaml::from_str::<JobProgress>(yaml_slice.trim()).ok()
}

/// Decides whether a newly parsed progress update should be emitted.
///
/// Emits when the `(percent, stage)` pair differs from the last emitted update,
/// or when at least `min_interval` has elapsed since the last emission —
/// whichever comes first. This keeps a chatty plugin from flooding the shared
/// job tracker write lock and IPC event channel with redundant or
/// high-frequency progress lines.
///
/// # Purity
/// Pure deterministic predicate over explicit timestamps (`now` is passed in);
/// zero I/O, zero locking, zero clock reads.
pub(super) fn should_emit_progress(
    last: Option<(u8, &str, Instant)>,
    next: &JobProgress,
    now: Instant,
    min_interval: Duration,
) -> bool {
    match last {
        None => true,
        Some((last_pct, last_stage, last_at)) => {
            (last_pct, last_stage) != (next.percent, next.stage.as_str())
                || now.duration_since(last_at) >= min_interval
        }
    }
}

/// Decides how a cancellation may signal `pid`.
///
/// Guards the cases that can take down more than the plugin: PID 0 and 1, our
/// own process, and a process group that is not actually the child's.
///
/// # Purity
/// Pure deterministic decision function over integer PIDs; zero I/O or OS signal calls.
///
/// # Complexity
/// Time and Space: `O(1)`.
pub(super) fn kill_target(pid: u32, group_of_pid: Option<u32>, own_pid: u32) -> KillTarget {
    if pid <= 1 {
        return KillTarget::Refuse("reserved pid");
    }
    if pid == own_pid {
        return KillTarget::Refuse("would signal the app itself");
    }
    match group_of_pid {
        Some(group) if group == pid => KillTarget::Group,
        _ => KillTarget::Process,
    }
}

/// Recursively verifies that all mapping keys in a YAML value are strings.
///
/// # Purity
/// Pure deterministic tree traversal over `&serde_yaml::Value`; zero I/O, zero allocation.
fn has_only_string_keys(val: &serde_yaml::Value) -> bool {
    match val {
        serde_yaml::Value::Mapping(map) => map
            .iter()
            .all(|(k, v)| matches!(k, serde_yaml::Value::String(_)) && has_only_string_keys(v)),
        serde_yaml::Value::Sequence(seq) => seq.iter().all(has_only_string_keys),
        _ => true,
    }
}

/// Parses a plugin's raw `result.yaml` payload into a [`StandardJobResultDto`],
/// resolving relative artifact paths against `output_dir` cleanly via lazy iteration.
///
/// Disk existence and canonical sandbox boundary checks remain in the
/// imperative shell ([`super::supervisor`]).
///
/// # Purity
/// Pure deterministic YAML parsing and lazy artifact path resolution;
/// zero filesystem I/O, zero clock reads, zero side effects.
///
/// # Complexity
/// Time and Space: `O(s + m + a)` in raw YAML length `s`, metric entries `m`, and artifact entries `a`.
pub(super) fn parse_result_yaml(
    raw_yaml: &str,
    result_path: &Path,
    output_dir: &Path,
) -> Result<StandardJobResultDto, PluginError> {
    let yaml_val: serde_yaml::Value = serde_yaml::from_str(raw_yaml).map_err(|e| {
        PluginError::Serialization(format!(
            "Failed to parse result artifact at {:?}: {}",
            result_path, e
        ))
    })?;

    if !yaml_val.is_mapping() || !has_only_string_keys(&yaml_val) {
        return Err(PluginError::Serialization(format!(
            "Failed to parse result artifact at {:?}: expected YAML mapping with string keys",
            result_path
        )));
    }

    let val: serde_json::Value = serde_json::to_value(&yaml_val).map_err(|e| {
        PluginError::Serialization(format!(
            "Failed to convert result artifact at {:?}: {}",
            result_path, e
        ))
    })?;

    let job_id = val["execution_id"].as_str().unwrap_or_default().to_string();
    let status = val["status"].as_str().unwrap_or("failure").to_string();
    let execution_time_ms = val["execution_time_ms"].as_u64().unwrap_or(0);

    let metrics = val["metrics"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();

    let artifacts: HashMap<String, VerifiedArtifactDto> = val["artifacts"]
        .as_object()
        .map(|arts| {
            arts.iter()
                .map(|(key, art)| {
                    let fp_str = art["file_path"].as_str().unwrap_or_default();
                    let fp = if Path::new(fp_str).is_absolute() {
                        PathBuf::from(fp_str)
                    } else {
                        output_dir.join(fp_str)
                    };
                    let format_str = art["format"].as_str().unwrap_or_default().to_string();
                    let bounds = art["bounds"]
                        .as_array()
                        .map(|arr| arr.iter().filter_map(|b| b.as_f64()).collect::<Vec<f64>>());

                    (
                        key.clone(),
                        VerifiedArtifactDto {
                            file_path: fp.to_string_lossy().into_owned(),
                            format: format_str,
                            bounds,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let error = val["error"].as_str().map(|s| s.to_string());

    Ok(StandardJobResultDto {
        job_id,
        execution_time_ms,
        status,
        metrics,
        artifacts,
        error,
    })
}
