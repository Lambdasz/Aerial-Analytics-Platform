//! Backward-compatibility shim for execution result parsing and run history recording.
//!
//! Maintained as a compatibility bridge for Module 9 (Area & Plot Analytics).
//! Canonical execution result handling is performed by [`crate::plugin_manager::executor::get_job_result`],
//! which returns [`crate::plugin_manager::models::StandardJobResultDto`].
//!
//! ## Purity Boundary
//!
//! Data models and `From` conversions are strictly pure and perform no I/O or
//! mutation. [`parse_execution_result`] and [`record_run_history`] are impure
//! filesystem I/O boundaries that read and write YAML files on disk.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Analytical execution result parsed from `result.yaml` written by the plugin.
///
/// Retained as a compatibility contract; its former Module 9 user
/// (`plot_api.rs`) has been removed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionResult {
    pub status: String,
    pub metrics: serde_json::Value,
    pub output_files: Vec<String>,
    pub error_message: Option<String>,
}

impl From<&crate::plugin_manager::models::StandardJobResultDto> for ExecutionResult {
    /// Converts a borrowed [`StandardJobResultDto`](crate::plugin_manager::models::StandardJobResultDto) into a legacy [`ExecutionResult`].
    ///
    /// # Purity
    /// Pure transformation over immutable input; performs no I/O or side effects.
    fn from(dto: &crate::plugin_manager::models::StandardJobResultDto) -> Self {
        Self {
            status: dto.status.clone(),
            metrics: serde_json::Value::Object(
                dto.metrics
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            ),
            output_files: dto
                .artifacts
                .values()
                .map(|a| a.file_path.clone())
                .collect(),
            error_message: dto.error.clone(),
        }
    }
}

impl From<crate::plugin_manager::models::StandardJobResultDto> for ExecutionResult {
    /// Converts an owned [`StandardJobResultDto`](crate::plugin_manager::models::StandardJobResultDto) into a legacy [`ExecutionResult`].
    ///
    /// # Purity
    /// Pure transformation; delegates to [`From<&StandardJobResultDto>`](From::from) with no I/O or side effects.
    fn from(dto: crate::plugin_manager::models::StandardJobResultDto) -> Self {
        Self::from(&dto)
    }
}

impl From<&ExecutionResult> for crate::plugin_manager::models::StandardJobResultDto {
    /// Converts a borrowed legacy [`ExecutionResult`] into a canonical [`StandardJobResultDto`](crate::plugin_manager::models::StandardJobResultDto).
    ///
    /// # Purity
    /// Pure transformation over immutable input; performs no I/O or side effects.
    fn from(res: &ExecutionResult) -> Self {
        let metrics_map = match &res.metrics {
            serde_json::Value::Object(map) => {
                map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
            }
            _ => std::collections::HashMap::new(),
        };

        let artifacts_map = res
            .output_files
            .iter()
            .enumerate()
            .map(|(idx, path)| {
                (
                    format!("artifact_{idx}"),
                    crate::plugin_manager::models::VerifiedArtifactDto {
                        file_path: path.clone(),
                        format: "application/octet-stream".to_string(),
                        bounds: None,
                    },
                )
            })
            .collect();

        Self {
            job_id: String::new(),
            execution_time_ms: 0,
            status: res.status.clone(),
            metrics: metrics_map,
            artifacts: artifacts_map,
            error: res.error_message.clone(),
        }
    }
}

impl From<ExecutionResult> for crate::plugin_manager::models::StandardJobResultDto {
    /// Converts an owned legacy [`ExecutionResult`] into a canonical [`StandardJobResultDto`](crate::plugin_manager::models::StandardJobResultDto).
    ///
    /// # Purity
    /// Pure transformation; delegates to [`From<&ExecutionResult>`](From::from) with no I/O or side effects.
    fn from(res: ExecutionResult) -> Self {
        Self::from(&res)
    }
}

/// Historical record entry capturing execution outcome and output file paths.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunHistoryEntry {
    pub timestamp: String,
    pub plugin_id: String,
    pub status: String,
    pub output_dir: String,
    pub output_files: Vec<String>,
}

/// Reads and parses `result.yaml` from `output_dir` into an [`ExecutionResult`].
///
/// # Purity
/// Impure filesystem I/O: checks for and reads `result.yaml` from `output_dir`.
pub fn parse_execution_result(output_dir: &Path) -> Result<ExecutionResult, String> {
    let result_file = output_dir.join("result.yaml");
    if !result_file.exists() {
        return Err("result.yaml not found in output directory.".to_string());
    }

    let content = fs::read_to_string(&result_file)
        .map_err(|e| format!("Failed to read result.yaml: {}", e))?;

    let result: ExecutionResult = serde_yaml::from_str(&content)
        .map_err(|e| format!("result.yaml contains invalid YAML: {}", e))?;

    if result.status == "error" {
        let msg = result
            .error_message
            .unwrap_or_else(|| "Unknown plugin error.".to_string());
        return Err(format!("Plugin execution failed: {}", msg));
    }

    Ok(result)
}

/// Appends a [`RunHistoryEntry`] to the YAML run history file at `history_file_path`.
///
/// # Purity
/// Impure filesystem I/O: reads existing history YAML if present and writes updated YAML to disk.
pub fn record_run_history(history_file_path: &Path, entry: RunHistoryEntry) -> Result<(), String> {
    let previous: Vec<RunHistoryEntry> = if history_file_path.exists() {
        let content = fs::read_to_string(history_file_path)
            .map_err(|e| format!("Failed to read run history: {}", e))?;
        serde_yaml::from_str(&content).unwrap_or_default()
    } else {
        Vec::new()
    };

    let history: Vec<RunHistoryEntry> =
        previous.into_iter().chain(std::iter::once(entry)).collect();

    let yaml_data = serde_yaml::to_string(&history)
        .map_err(|e| format!("Failed to serialise run history YAML: {}", e))?;

    fs::write(history_file_path, yaml_data)
        .map_err(|e| format!("Failed to write run history file: {}", e))?;

    Ok(())
}

#[cfg(test)]
#[path = "result_handler_tests.rs"]
mod tests;
