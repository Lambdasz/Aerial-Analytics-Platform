//! # Domain 2 (Pure Core): Installation & Parameter Validation
//!
//! Pure functional validation and bundle assembly for plugin installation and
//! parameter configuration. Performs zero I/O, clock reads, or state mutation.

use std::path::{Path, PathBuf};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{
    extract_parameters_slice, is_valid_plugin_id, InputsSpec, PluginBundle, PluginManifest,
    PluginSource,
};

/// Resolves the plugin root directory from staging inspection results.
///
/// `has_root_plugin_yaml` indicates whether `plugin.yaml` exists directly in
/// `staging_root`; `candidates` contains top-level subdirectories containing
/// `plugin.yaml`.
///
/// # Purity
/// Pure deterministic path selection; performs no filesystem I/O or mutation.
pub(super) fn resolve_staged_plugin_root(
    staging_root: &Path,
    has_root_plugin_yaml: bool,
    candidates: Vec<PathBuf>,
) -> Result<PathBuf, PluginError> {
    if has_root_plugin_yaml {
        return Ok(staging_root.to_path_buf());
    }
    if candidates.is_empty() {
        return Err(PluginError::ManifestInvalid {
            path: "plugin.yaml".to_string(),
            message: "plugin.yaml not found in archive root or subdirectory".to_string(),
        });
    }
    if candidates.len() > 1 {
        return Err(PluginError::ManifestInvalid {
            path: "plugin.yaml".to_string(),
            message: format!(
                "Ambiguous archive: multiple plugin directories with plugin.yaml found ({})",
                candidates.len()
            ),
        });
    }
    Ok(candidates
        .into_iter()
        .next()
        .expect("candidates verified to have length 1"))
}

/// Validates whether a plugin can be installed based on ID format, active job
/// status, and existing source in the registry or state store.
///
/// # Purity
/// Pure deterministic validation over borrowed arguments; zero I/O, zero side effects.
pub(super) fn validate_installation_preconditions(
    plugin_id: &str,
    is_job_active: bool,
    existing_registry_source: Option<&str>,
    existing_state_source: Option<&PluginSource>,
) -> Result<(), PluginError> {
    if !is_valid_plugin_id(plugin_id) {
        return Err(PluginError::SecurityViolation(format!(
            "Invalid plugin id '{}': must match ^[a-z0-9-_]+$",
            plugin_id
        )));
    }

    if is_job_active {
        return Err(PluginError::ExecutionError(format!(
            "Cannot overwrite plugin '{}' because it is currently executing a job",
            plugin_id
        )));
    }

    if let Some("builtin") = existing_registry_source {
        return Err(PluginError::SecurityViolation(format!(
            "Cannot overwrite builtin plugin '{}'",
            plugin_id
        )));
    }

    if let Some(PluginSource::Builtin) = existing_state_source {
        return Err(PluginError::SecurityViolation(format!(
            "Cannot overwrite builtin plugin '{}'",
            plugin_id
        )));
    }

    Ok(())
}

/// Assembles a user-installed [`PluginBundle`] from validated components.
///
/// # Purity
/// Pure deterministic constructor; zero I/O, zero side effects.
pub(super) fn assemble_user_plugin_bundle(
    target_dir: PathBuf,
    manifest: PluginManifest,
    inputs_spec: InputsSpec,
    inputs_raw: serde_json::Value,
    parameters_raw: serde_json::Value,
    outputs_raw: serde_json::Value,
) -> PluginBundle {
    PluginBundle {
        install_path: target_dir,
        manifest,
        inputs_spec,
        inputs_raw,
        parameters_raw,
        outputs_raw,
        enabled: true,
        source: "user".to_string(),
        health_status: "unknown".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}

/// Validates custom parameter overrides against constraints declared in `plugin.yaml`.
///
/// Evaluates each `(key, value)` override lazily via iterator combinators
/// without allocating intermediate collections or mutating inputs.
///
/// # Purity
/// Pure sequential validation over immutable JSON references; zero I/O, zero mutation.
///
/// # Complexity
/// Time: `O(k * p)` across `k` custom override entries and `p` declared schema parameters;
/// Space: `O(o)` where `o` is options length for validated `select` fields.
pub(super) fn validate_custom_parameters(
    parameters_raw: &serde_json::Value,
    custom_params: &serde_json::Value,
) -> Result<(), PluginError> {
    let custom_obj = custom_params
        .as_object()
        .ok_or_else(|| PluginError::SubcontractInvalid {
            path: "plugin.yaml".to_string(),
            message: "Custom parameters must be an object".to_string(),
        })?;

    let defined_params = extract_parameters_slice(parameters_raw).unwrap_or(&[]);

    custom_obj.iter().try_for_each(|(key, val)| {
        let param_def = defined_params
            .iter()
            .find(|p| p.get("name").and_then(|n| n.as_str()) == Some(key))
            .ok_or_else(|| PluginError::SubcontractInvalid {
                path: "plugin.yaml".to_string(),
                message: format!("Unknown parameter '{}'", key),
            })?;

        let param_type = param_def.get("type").and_then(|t| t.as_str()).unwrap_or("");

        match param_type {
            "boolean" => {
                if !val.is_boolean() {
                    return Err(PluginError::SubcontractInvalid {
                        path: "plugin.yaml".to_string(),
                        message: format!("Parameter '{}' must be a boolean", key),
                    });
                }
            }
            "string" => {
                if !val.is_string() {
                    return Err(PluginError::SubcontractInvalid {
                        path: "plugin.yaml".to_string(),
                        message: format!("Parameter '{}' must be a string", key),
                    });
                }
            }
            "select" => {
                let str_val = val
                    .as_str()
                    .ok_or_else(|| PluginError::SubcontractInvalid {
                        path: "plugin.yaml".to_string(),
                        message: format!(
                            "Parameter '{}' must be a string matching one of the options",
                            key
                        ),
                    })?;
                let options_arr = param_def
                    .get("options")
                    .and_then(|o| o.as_array())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                if !options_arr
                    .iter()
                    .any(|item| item.as_str() == Some(str_val))
                {
                    let allowed: Vec<&str> = options_arr
                        .iter()
                        .filter_map(|item| item.as_str())
                        .collect();
                    return Err(PluginError::SubcontractInvalid {
                        path: "plugin.yaml".to_string(),
                        message: format!(
                            "Parameter '{}' value '{}' is not one of the allowed options: {:?}",
                            key, str_val, allowed
                        ),
                    });
                }
            }
            "number" => {
                let num = val
                    .as_f64()
                    .ok_or_else(|| PluginError::SubcontractInvalid {
                        path: "plugin.yaml".to_string(),
                        message: format!("Parameter '{}' must be a number", key),
                    })?;
                if let Some(min) = param_def.get("min").and_then(|m| m.as_f64()) {
                    if num < min {
                        return Err(PluginError::SubcontractInvalid {
                            path: "plugin.yaml".to_string(),
                            message: format!(
                                "Parameter '{}' value {} is below minimum {}",
                                key, num, min
                            ),
                        });
                    }
                }
                if let Some(max) = param_def.get("max").and_then(|m| m.as_f64()) {
                    if num > max {
                        return Err(PluginError::SubcontractInvalid {
                            path: "plugin.yaml".to_string(),
                            message: format!(
                                "Parameter '{}' value {} exceeds maximum {}",
                                key, num, max
                            ),
                        });
                    }
                }
            }
            other => {
                return Err(PluginError::SubcontractInvalid {
                    path: "plugin.yaml".to_string(),
                    message: format!(
                        "Unsupported parameter type '{}' for parameter '{}'",
                        other, key
                    ),
                });
            }
        }
        Ok(())
    })
}
