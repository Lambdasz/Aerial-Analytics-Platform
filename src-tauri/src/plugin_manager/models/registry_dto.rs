use super::contract::PluginManifest;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Inputs Specification (Conforms to schemas/plugin.schema.yaml)
// ---------------------------------------------------------------------------

/// Input data constraints and metadata requirements validated against `plugin.schema.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputsSpec {
    pub granularity: String,
    pub supported_mime_types: Vec<String>,
    #[serde(default)]
    pub requires_metadata: Vec<String>,
    #[serde(default)]
    pub optional_metadata: Vec<String>,
    #[serde(default)]
    pub supports_aoi: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_format: Option<String>,
}

// ---------------------------------------------------------------------------
// In-Memory Plugin Bundle & DTOs for IPC and Cross-Module Usage
// ---------------------------------------------------------------------------

/// In-memory bundle aggregating manifest, sub-contracts, and physical installation path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginBundle {
    pub install_path: PathBuf,
    pub manifest: PluginManifest,
    pub inputs_spec: InputsSpec,
    pub inputs_raw: serde_json::Value,
    pub parameters_raw: serde_json::Value,
    pub outputs_raw: serde_json::Value,
    pub enabled: bool,
    pub health_status: String,
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
}

impl PluginBundle {
    /// Projects a lightweight [`PluginSummaryDto`] view for registry listings and compatibility queries.
    ///
    /// # Purity
    /// Pure read-only DTO projection; performs no I/O or mutation.
    ///
    /// # Complexity
    /// Time: `O(1)` over fixed manifest scalar fields (cloning short metadata strings); Space: `O(1)`.
    pub fn to_summary(&self) -> PluginSummaryDto {
        PluginSummaryDto {
            id: self.manifest.metadata.id.clone(),
            name: self.manifest.metadata.name.clone(),
            version: self.manifest.metadata.version.clone(),
            author: self
                .manifest
                .metadata
                .author
                .clone()
                .unwrap_or_else(|| "Unknown".to_string()),
            category: self
                .manifest
                .metadata
                .category
                .clone()
                .unwrap_or_else(|| "General".to_string()),
            description: self.manifest.metadata.description.clone(),
            tags: self.manifest.metadata.tags.clone(),
            runtime_type: self.manifest.runtime.runtime_type.clone(),
            enabled: self.enabled,
            health_status: self.health_status.clone(),
            consumes: self
                .manifest
                .consumes
                .iter()
                .map(|c| PluginConsumptionSummaryDto {
                    from_plugin: c.from_plugin.clone(),
                    artifact: c.artifact.clone(),
                    path_param: c.path_param.clone(),
                })
                .collect(),
        }
    }
}

/// Summary projection of an upstream artifact consumption rule for frontend batch UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginConsumptionSummaryDto {
    pub from_plugin: String,
    pub artifact: String,
    pub path_param: String,
}

/// Lightweight summary DTO for UI lists, dropdowns, and cards (Modules 1, 3, 11).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginSummaryDto {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub category: String,
    pub description: String,
    pub tags: Vec<String>,
    pub runtime_type: String,
    pub enabled: bool,
    pub health_status: String,
    #[serde(default)]
    pub consumes: Vec<PluginConsumptionSummaryDto>,
}

/// Target descriptor specifying image characteristics for compatibility filtering.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TargetDescriptorDto {
    pub granularity: String,
    pub mime_type: String,
    pub has_gps: bool,
    pub has_altitude: bool,
    pub has_aoi: bool,
    #[serde(default = "default_true")]
    pub has_resolution: bool,
}

fn default_true() -> bool {
    true
}

/// Fully resolved plugin bundle DTO delivered to frontend forms and modals.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginDetailsDto {
    pub manifest: PluginManifest,
    pub parameters: serde_json::Value,
    pub inputs: serde_json::Value,
    pub outputs: serde_json::Value,
    pub install_path: String,
    pub enabled: bool,
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
}

/// Diagnostic health status response emitted by plugin entrypoint pre-flight checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthStatusDto {
    pub status: String,
    pub plugin_id: String,
    pub version: String,
    pub details: Option<serde_json::Value>,
    pub error: Option<String>,
}
