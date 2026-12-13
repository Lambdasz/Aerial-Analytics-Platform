//! Pure YAML parsing and header validation for unified `plugin.yaml` contracts.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use std::collections::{HashMap, HashSet};

use super::super::error::PluginError;
use super::super::models::{
    extract_parameters_slice, is_valid_plugin_id, InputsSpec, PluginArtifactConsumption,
    PluginManifest, UnifiedPluginContract,
};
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

/// Returns `true` when `key` matches canonical `^[a-z0-9_]+$` identifier syntax.
fn is_valid_snake_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Maps `PluginError::SubcontractInvalid` concisely for manifest validation failures.
fn subcontract_err(path_label: &str, message: impl Into<String>) -> PluginError {
    PluginError::SubcontractInvalid {
        path: path_label.to_string(),
        message: message.into(),
    }
}

/// Validates declared upstream `consumes` entries against plugin ID and parameter definitions.
///
/// # Purity
/// Pure deterministic validator; zero I/O, zero mutation.
fn validate_consumes(
    plugin_id: &str,
    consumes: &[PluginArtifactConsumption],
    parameters_raw: &serde_json::Value,
    path_label: &str,
) -> Result<(), PluginError> {
    if consumes.is_empty() {
        return Ok(());
    }

    let param_types: HashMap<&str, &str> = extract_parameters_slice(parameters_raw)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?;
            let kind = p.get("type")?.as_str()?;
            Some((name, kind))
        })
        .collect();

    let mut seen_path_params: HashSet<&str> = HashSet::with_capacity(consumes.len());

    for (idx, rule) in consumes.iter().enumerate() {
        if !is_valid_plugin_id(&rule.from_plugin) {
            return Err(subcontract_err(
                path_label,
                format!(
                    "consumes[{idx}].from_plugin '{}' must match ^[a-z0-9-_]+$",
                    rule.from_plugin
                ),
            ));
        }
        if rule.from_plugin == plugin_id {
            return Err(subcontract_err(
                path_label,
                format!("consumes[{idx}] cannot reference its own plugin id '{plugin_id}'"),
            ));
        }
        if !is_valid_snake_key(&rule.artifact) {
            return Err(subcontract_err(
                path_label,
                format!(
                    "consumes[{idx}].artifact '{}' must match ^[a-z0-9_]+$",
                    rule.artifact
                ),
            ));
        }
        if !seen_path_params.insert(rule.path_param.as_str()) {
            return Err(subcontract_err(
                path_label,
                format!(
                    "consumes[{idx}].path_param '{}' duplicates an earlier rule",
                    rule.path_param
                ),
            ));
        }
        match param_types.get(rule.path_param.as_str()).copied() {
            Some("string") => {}
            Some(other) => {
                return Err(subcontract_err(
                    path_label,
                    format!(
                        "consumes[{idx}].path_param '{}' must reference a 'string' parameter, found '{other}'",
                        rule.path_param
                    ),
                ));
            }
            None => {
                return Err(subcontract_err(
                    path_label,
                    format!(
                        "consumes[{idx}].path_param '{}' is not declared in parameters",
                        rule.path_param
                    ),
                ));
            }
        }
        if rule
            .format_prefix
            .as_deref()
            .is_some_and(|prefix| prefix.trim().is_empty())
        {
            return Err(subcontract_err(
                path_label,
                format!("consumes[{idx}].format_prefix must not be blank when present"),
            ));
        }
        let mut set_params_map: HashMap<String, serde_json::Value> =
            HashMap::with_capacity(rule.set_params.len());
        for (key, value) in &rule.set_params {
            if key == &rule.path_param {
                return Err(subcontract_err(
                    path_label,
                    format!("consumes[{idx}].set_params cannot overwrite path_param '{key}'"),
                ));
            }
            let Some(&param_type) = param_types.get(key.as_str()) else {
                return Err(subcontract_err(
                    path_label,
                    format!("consumes[{idx}].set_params key '{key}' is not declared in parameters"),
                ));
            };
            if value.is_null() {
                return Err(subcontract_err(
                    path_label,
                    format!("consumes[{idx}].set_params['{key}'] cannot be null"),
                ));
            }
            if param_type == "string" && !value.is_string() {
                return Err(subcontract_err(
                    path_label,
                    format!("consumes[{idx}].set_params['{key}'] must be a string"),
                ));
            }
            set_params_map.insert(key.clone(), value.clone());
        }
        if !set_params_map.is_empty() {
            crate::plugin_manager::executor::validate_parameters(parameters_raw, &set_params_map)
                .map_err(|err| {
                subcontract_err(
                    path_label,
                    format!("consumes[{idx}].set_params invalid: {err}"),
                )
            })?;
        }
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
    validate_consumes(
        &manifest.metadata.id,
        &manifest.consumes,
        &contract.parameters,
        "plugin.yaml",
    )?;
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
