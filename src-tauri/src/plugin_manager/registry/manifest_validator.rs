//! Pure YAML parsing and header validation for unified `plugin.yaml` contracts.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use super::super::error::PluginError;
use super::super::models::{is_valid_plugin_id, InputsSpec, PluginManifest, UnifiedPluginContract};
use super::index::is_safe_relative_path;
use super::section_validators::{
    validate_inputs_value, validate_outputs_value, validate_parameters_value,
};

/// Validated components extracted from a unified single-file `plugin.yaml` contract.
#[derive(Debug, Clone)]
pub(crate) struct ValidatedPluginContract {
    pub manifest: PluginManifest,
    pub parameters_raw: serde_json::Value,
    pub inputs_spec: InputsSpec,
    pub inputs_raw: serde_json::Value,
    pub outputs_raw: serde_json::Value,
}

/// Constructs a `PluginError::ManifestInvalid` for the given contract path and error message.
fn manifest_err(path_label: &str, message: impl Into<String>) -> PluginError {
    PluginError::ManifestInvalid {
        path: path_label.to_string(),
        message: message.into(),
    }
}

/// Validates manifest header fields (`manifest_version`, `metadata`, `runtime`) of a `plugin.yaml` contract.
///
/// # Purity
/// Pure deterministic validator; zero mutation, zero I/O, zero side effects.
fn validate_manifest_header(
    manifest: &PluginManifest,
    path_label: &str,
) -> Result<(), PluginError> {
    if manifest.manifest_version < 1 {
        return Err(manifest_err(path_label, "manifest_version must be >= 1"));
    }

    let id = &manifest.metadata.id;
    if !is_valid_plugin_id(id) {
        return Err(manifest_err(
            path_label,
            format!("Plugin id '{id}' must match ^[a-z0-9-_]+$"),
        ));
    }

    if manifest.metadata.name.trim().is_empty() {
        return Err(manifest_err(path_label, "metadata.name must not be empty"));
    }

    let version = &manifest.metadata.version;
    let valid_semver = version.split('.').try_fold(0usize, |count, part| {
        if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            Some(count + 1)
        } else {
            None
        }
    }) == Some(3);
    if !valid_semver {
        return Err(manifest_err(
            path_label,
            format!("Version '{version}' does not conform to semver (\\d+\\.\\d+\\.\\d+)"),
        ));
    }

    const VALID_CATEGORIES: &[&str] = &[
        "vegetation",
        "tree_detection",
        "tree_counting",
        "land_cover",
        "temporal",
        "elevation",
        "analytics",
        "utility",
        "general",
    ];
    if let Some(cat) = manifest
        .metadata
        .category
        .as_deref()
        .filter(|c| !VALID_CATEGORIES.contains(c))
    {
        return Err(manifest_err(
            path_label,
            format!("Invalid category '{cat}', must be one of: {VALID_CATEGORIES:?}"),
        ));
    }

    let rt = manifest.runtime.runtime_type.as_str();
    if !matches!(rt, "python" | "binary" | "wasm") {
        return Err(manifest_err(
            path_label,
            format!("Unsupported runtime type '{rt}', must be 'python', 'binary', or 'wasm'"),
        ));
    }

    if manifest.runtime.entrypoint.trim().is_empty()
        || !is_safe_relative_path(&manifest.runtime.entrypoint)
    {
        return Err(manifest_err(
            path_label,
            format!(
                "runtime.entrypoint '{}' must be a safe non-empty relative path without parent traversal",
                manifest.runtime.entrypoint
            ),
        ));
    }

    Ok(())
}

/// Parses and strictly validates a unified single-file `plugin.yaml` contract against `plugin.schema.yaml`.
///
/// # Purity
/// Pure deterministic YAML parser and contract validator; zero mutation, zero I/O, zero side effects.
///
/// # Complexity
/// Time and Space: `O(s)` in YAML byte length `s` across manifest, parameter, input, and output sections.
pub(crate) fn parse_and_validate_plugin_yaml(
    raw_yaml: &str,
) -> Result<ValidatedPluginContract, PluginError> {
    let contract: UnifiedPluginContract =
        serde_yaml::from_str(raw_yaml).map_err(|e| PluginError::ManifestInvalid {
            path: "plugin.yaml".to_string(),
            message: e.to_string(),
        })?;

    let manifest = PluginManifest::from_contract(&contract);
    validate_manifest_header(&manifest, "plugin.yaml")?;
    validate_parameters_value(&contract.parameters, "plugin.yaml")?;
    let inputs_spec = validate_inputs_value(&contract.inputs, "plugin.yaml")?;
    validate_outputs_value(&contract.outputs, "plugin.yaml")?;
    crate::plugin_manager::assets::core::validate_assets(&contract.assets).map_err(|message| {
        PluginError::SubcontractInvalid {
            path: "plugin.yaml".to_string(),
            message,
        }
    })?;

    Ok(ValidatedPluginContract {
        manifest,
        parameters_raw: contract.parameters,
        inputs_spec,
        inputs_raw: contract.inputs,
        outputs_raw: contract.outputs,
    })
}
