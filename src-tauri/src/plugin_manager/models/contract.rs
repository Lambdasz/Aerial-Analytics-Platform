use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Plugin Manifest Definition (Conforms to schemas/plugin.schema.yaml)
// ---------------------------------------------------------------------------

/// Metadata describing plugin identity, author, version, and categorization.
///
/// Corresponds to the `metadata` block in `plugin.yaml` conforming to `plugin.schema.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    pub description: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub min_core_version: Option<String>,
}

/// Runtime execution environment configuration for the plugin.
///
/// Declares whether the plugin executes via Python virtualenv, native compiled binary, or WebAssembly.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginRuntime {
    #[serde(rename = "type")]
    pub runtime_type: String, // "python" | "binary" | "wasm"
    pub entrypoint: String,
    #[serde(default)]
    pub min_python_version: Option<String>,
    #[serde(default)]
    pub dependencies_file: Option<String>,
    #[serde(default)]
    pub healthcheck_flag: Option<String>,
}

/// Hardware GPU acceleration configuration and requirements for the plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginGpuConfig {
    #[serde(default = "default_gpu_support")]
    pub support: String, // "none" | "optional" | "required"
    #[serde(default)]
    pub driver: Option<String>,
}

fn default_gpu_support() -> String {
    "none".to_string()
}

/// Subprocess execution constraints including timeouts and concurrency limits.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginExecutionConfig {
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "default_provides_output_dir")]
    pub provides_output_dir_arg: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: String, // "sequential" | "parallel"
    #[serde(default)]
    pub gpu: Option<PluginGpuConfig>,
}

fn default_timeout() -> u64 {
    60
}

fn default_provides_output_dir() -> bool {
    true
}

fn default_concurrency() -> String {
    "sequential".to_string()
}

/// Canonical plugin manifest model strictly validated against `plugin.schema.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    #[serde(default, rename = "$schema")]
    pub schema: Option<String>,
    pub manifest_version: u32,
    pub metadata: PluginMetadata,
    pub runtime: PluginRuntime,
    #[serde(default)]
    pub execution: Option<PluginExecutionConfig>,
}

/// Unified single-file plugin contract (`plugin.yaml`) conforming to `schemas/plugin.schema.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UnifiedPluginContract {
    #[serde(default, rename = "$schema")]
    pub schema: Option<String>,
    pub manifest_version: u32,
    pub metadata: PluginMetadata,
    pub runtime: PluginRuntime,
    #[serde(default)]
    pub execution: Option<PluginExecutionConfig>,
    pub parameters: serde_json::Value,
    pub inputs: serde_json::Value,
    pub outputs: serde_json::Value,
    #[serde(default)]
    pub examples: Option<serde_json::Value>,
}

impl PluginManifest {
    /// Projects a [`PluginManifest`] view from a parsed [`UnifiedPluginContract`].
    ///
    /// # Purity
    /// Pure deterministic struct projection; zero I/O, zero side effects.
    pub(crate) fn from_contract(contract: &UnifiedPluginContract) -> Self {
        Self {
            schema: contract.schema.clone(),
            manifest_version: contract.manifest_version,
            metadata: contract.metadata.clone(),
            runtime: contract.runtime.clone(),
            execution: contract.execution.clone(),
        }
    }
}

/// Extracts the parameter definition slice from either a bare array `[...]` (unified `plugin.yaml`)
/// or a wrapped `{ "parameters": [...] }` object (legacy `parameters.json`).
///
/// # Purity
/// Pure deterministic reference inspection; zero I/O, zero allocations.
pub(crate) fn extract_parameters_slice(raw: &serde_json::Value) -> Option<&[serde_json::Value]> {
    if let Some(arr) = raw.as_array() {
        Some(arr.as_slice())
    } else {
        raw.get("parameters")?.as_array().map(Vec::as_slice)
    }
}
