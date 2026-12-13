//! Pure section validators for `parameters`, `inputs`, and `outputs` in `plugin.yaml`.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use super::super::error::PluginError;
use super::super::models::{extract_parameters_slice, InputsSpec};

const VALID_PARAM_TYPES: &[&str] = &["number", "boolean", "select", "string"];
const VALID_METRIC_TYPES: &[&str] = &["float", "integer", "string", "boolean"];

/// Constructs a `PluginError::SubcontractInvalid` for the given contract path and error message.
fn subcontract_err(path_label: &str, message: impl Into<String>) -> PluginError {
    PluginError::SubcontractInvalid {
        path: path_label.to_string(),
        message: message.into(),
    }
}

/// Validates a single parameter entry inside the `parameters` array.
fn validate_parameter_item(
    idx: usize,
    param: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    let p_obj = param.as_object().ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Parameter at index {idx} must be an object"),
        )
    })?;

    let name = p_obj.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Parameter at index {idx} missing required 'name'"),
        )
    })?;

    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(subcontract_err(
            path_label,
            format!("Parameter '{name}' must match pattern ^[a-z0-9_]+$"),
        ));
    }

    if p_obj
        .get("label")
        .and_then(|v| v.as_str())
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err(subcontract_err(
            path_label,
            format!("Parameter '{name}' missing required non-empty 'label'"),
        ));
    }

    let p_type = p_obj.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Parameter '{name}' missing required 'type'"),
        )
    })?;

    if !VALID_PARAM_TYPES.contains(&p_type) {
        return Err(subcontract_err(
            path_label,
            format!("Parameter '{name}' has invalid type '{p_type}', expected one of: {VALID_PARAM_TYPES:?}"),
        ));
    }

    if !p_obj.contains_key("default") {
        return Err(subcontract_err(
            path_label,
            format!("Parameter '{name}' missing required 'default' value"),
        ));
    }

    Ok(())
}

/// Validates a parsed parameters value (either a bare array `[...]` or `{ "parameters": [...] }`).
///
/// # Purity
/// Pure deterministic validator; zero I/O, zero mutation.
pub(super) fn validate_parameters_value(
    params_val: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    let params_arr = extract_parameters_slice(params_val).ok_or_else(|| {
        subcontract_err(
            path_label,
            "Parameters definition must be an array or contain a 'parameters' array",
        )
    })?;

    params_arr
        .iter()
        .enumerate()
        .try_for_each(|(idx, param)| validate_parameter_item(idx, param, path_label))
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
        subcontract_err(
            path_label,
            format!("Failed to parse inputs specification: {e}"),
        )
    })?;

    if inputs_spec.supported_mime_types.is_empty() {
        return Err(subcontract_err(
            path_label,
            "supported_mime_types must contain at least one MIME type",
        ));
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
        return Err(subcontract_err(
            path_label,
            format!(
                "Invalid granularity '{}', expected one of: {:?}",
                inputs_spec.granularity, VALID_GRANULARITIES
            ),
        ));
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
        return Err(subcontract_err(
            path_label,
            format!(
                "Unsupported MIME type '{invalid_mime}', expected one of: {VALID_MIME_TYPES:?}"
            ),
        ));
    }

    Ok(inputs_spec)
}

/// Validates a single metric entry inside `outputs.metrics`.
fn validate_metric_item(
    idx: usize,
    metric: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    let m_obj = metric.as_object().ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Metric at index {idx} must be an object"),
        )
    })?;

    let key = m_obj.get("key").and_then(|v| v.as_str()).ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Metric at index {idx} missing required 'key'"),
        )
    })?;

    let m_type = m_obj.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
        subcontract_err(
            path_label,
            format!("Metric '{key}' missing required 'type'"),
        )
    })?;

    if !VALID_METRIC_TYPES.contains(&m_type) {
        return Err(subcontract_err(
            path_label,
            format!("Metric '{key}' has invalid type '{m_type}', expected one of: {VALID_METRIC_TYPES:?}"),
        ));
    }

    Ok(())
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
        return Err(subcontract_err(
            path_label,
            "Outputs definition must be an object",
        ));
    }

    let Some(metrics_val) = outputs_val.get("metrics").filter(|v| !v.is_null()) else {
        return Ok(());
    };

    let metrics_arr = metrics_val
        .as_array()
        .ok_or_else(|| subcontract_err(path_label, "Outputs 'metrics' must be an array"))?;

    metrics_arr
        .iter()
        .enumerate()
        .try_for_each(|(idx, metric)| validate_metric_item(idx, metric, path_label))
}
