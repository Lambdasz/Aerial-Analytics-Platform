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

/// Validates manifest header fields (`manifest_version`, `metadata`, `runtime`) of a `plugin.yaml` contract.
///
/// # Purity
/// Pure deterministic validator; zero mutation, zero I/O, zero side effects.
fn validate_manifest_header(
    manifest: &PluginManifest,
    path_label: &str,
) -> Result<(), PluginError> {
    if manifest.manifest_version < 1 {
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: "manifest_version must be >= 1".to_string(),
        });
    }

    let id = &manifest.metadata.id;
    if !is_valid_plugin_id(id) {
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: format!("Plugin id '{}' must match ^[a-z0-9-_]+$", id),
        });
    }

    if manifest.metadata.name.trim().is_empty() {
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: "metadata.name must not be empty".to_string(),
        });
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
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: format!(
                "Version '{}' does not conform to semver (\\d+\\.\\d+\\.\\d+)",
                version
            ),
        });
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
    if let Some(ref cat) = manifest.metadata.category {
        if !VALID_CATEGORIES.contains(&cat.as_str()) {
            return Err(PluginError::ManifestInvalid {
                path: path_label.to_string(),
                message: format!(
                    "Invalid category '{}', must be one of: {:?}",
                    cat, VALID_CATEGORIES
                ),
            });
        }
    }

    let rt = manifest.runtime.runtime_type.as_str();
    if rt != "python" && rt != "binary" && rt != "wasm" {
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: format!(
                "Unsupported runtime type '{}', must be 'python', 'binary', or 'wasm'",
                rt
            ),
        });
    }

    if manifest.runtime.entrypoint.trim().is_empty()
        || !is_safe_relative_path(&manifest.runtime.entrypoint)
    {
        return Err(PluginError::ManifestInvalid {
            path: path_label.to_string(),
            message: format!(
                "runtime.entrypoint '{}' must be a safe non-empty relative path without parent traversal",
                manifest.runtime.entrypoint
            ),
        });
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
