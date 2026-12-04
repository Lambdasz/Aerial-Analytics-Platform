//! Pure section validators for `parameters`, `inputs`, and `outputs` in `plugin.yaml`.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use super::super::error::PluginError;
use super::super::models::{extract_parameters_slice, InputsSpec};

/// Validates a parsed parameters value (either a bare array `[...]` or `{ "parameters": [...] }`).
///
/// # Purity
/// Pure deterministic validator; zero I/O, zero mutation.
pub(super) fn validate_parameters_value(
    params_val: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    let params_arr =
        extract_parameters_slice(params_val).ok_or_else(|| PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: "Parameters definition must be an array or contain a 'parameters' array"
                .to_string(),
        })?;

    const VALID_PARAM_TYPES: &[&str] = &["number", "boolean", "select", "string"];
    params_arr
        .iter()
        .enumerate()
        .try_for_each(|(idx, p)| -> Result<(), PluginError> {
            let p_obj = p
                .as_object()
                .ok_or_else(|| PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter at index {} must be an object", idx),
                })?;

            let name = p_obj.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
                PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter at index {} missing required 'name'", idx),
                }
            })?;

            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                return Err(PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter '{}' must match pattern ^[a-z0-9_]+$", name),
                });
            }

            if p_obj
                .get("label")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            {
                return Err(PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter '{}' missing required non-empty 'label'", name),
                });
            }

            let p_type = p_obj.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
                PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter '{}' missing required 'type'", name),
                }
            })?;

            if !VALID_PARAM_TYPES.contains(&p_type) {
                return Err(PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!(
                        "Parameter '{}' has invalid type '{}', expected one of: {:?}",
                        name, p_type, VALID_PARAM_TYPES
                    ),
                });
            }

            if !p_obj.contains_key("default") {
                return Err(PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: format!("Parameter '{}' missing required 'default' value", name),
                });
            }

            Ok(())
        })?;

    Ok(())
}

/// Validates a parsed inputs specification value and projects [`InputsSpec`].
///
/// # Purity
/// Pure deterministic validator; zero I/O, zero mutation.
pub(super) fn validate_inputs_value(
    inputs_val: &serde_json::Value,
    path_label: &str,
) -> Result<InputsSpec, PluginError> {
    let inputs_spec: InputsSpec = serde_json::from_value(inputs_val.clone()).map_err(|e| {
        PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: format!("Failed to parse inputs specification: {}", e),
        }
    })?;

    if inputs_spec.supported_mime_types.is_empty() {
        return Err(PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: "supported_mime_types must contain at least one MIME type".to_string(),
        });
    }

    const VALID_GRANULARITIES: &[&str] = &[
        "single_image",
        "image_pair",
        "batch",
        "session",
        "flight_session",
        "multi_image",
    ];
    if !VALID_GRANULARITIES.contains(&inputs_spec.granularity.as_str()) {
        return Err(PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: format!(
                "Invalid granularity '{}', expected one of: {:?}",
                inputs_spec.granularity, VALID_GRANULARITIES
            ),
        });
    }

    const VALID_MIME_TYPES: &[&str] = &[
        "image/jpeg",
        "image/png",
        "image/tiff",
        "application/x-geotiff",
    ];
    if let Some(invalid_mime) = inputs_spec
        .supported_mime_types
        .iter()
        .find(|mime| !VALID_MIME_TYPES.contains(&mime.to_ascii_lowercase().as_str()))
    {
        return Err(PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: format!(
                "Unsupported MIME type '{}', expected one of: {:?}",
                invalid_mime, VALID_MIME_TYPES
            ),
        });
    }

    Ok(inputs_spec)
}

/// Validates a parsed outputs definition value (must be an object; optional `metrics` entries must
/// have `key` and supported `type`).
///
/// # Purity
/// Pure deterministic validator; zero I/O, zero mutation.
pub(super) fn validate_outputs_value(
    outputs_val: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    if !outputs_val.is_object() {
        return Err(PluginError::SubcontractInvalid {
            path: path_label.to_string(),
            message: "Outputs definition must be an object".to_string(),
        });
    }

    if let Some(metrics_val) = outputs_val.get("metrics").filter(|v| !v.is_null()) {
        let metrics_arr =
            metrics_val
                .as_array()
                .ok_or_else(|| PluginError::SubcontractInvalid {
                    path: path_label.to_string(),
                    message: "Outputs 'metrics' must be an array".to_string(),
                })?;
        const VALID_METRIC_TYPES: &[&str] = &["float", "integer", "string", "boolean"];
        metrics_arr
            .iter()
            .enumerate()
            .try_for_each(|(idx, m)| -> Result<(), PluginError> {
                let m_obj = m
                    .as_object()
                    .ok_or_else(|| PluginError::SubcontractInvalid {
                        path: path_label.to_string(),
                        message: format!("Metric at index {} must be an object", idx),
                    })?;
                let key = m_obj.get("key").and_then(|v| v.as_str()).ok_or_else(|| {
                    PluginError::SubcontractInvalid {
                        path: path_label.to_string(),
                        message: format!("Metric at index {} missing required 'key'", idx),
                    }
                })?;
                let m_type = m_obj.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
                    PluginError::SubcontractInvalid {
                        path: path_label.to_string(),
                        message: format!("Metric '{}' missing required 'type'", key),
                    }
                })?;
                if !VALID_METRIC_TYPES.contains(&m_type) {
                    return Err(PluginError::SubcontractInvalid {
                        path: path_label.to_string(),
                        message: format!(
                            "Metric '{}' has invalid type '{}', expected one of: {:?}",
                            key, m_type, VALID_METRIC_TYPES
                        ),
                    });
                }
                Ok(())
            })?;
    }

    Ok(())
}
