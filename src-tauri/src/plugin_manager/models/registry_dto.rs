use super::contract::PluginManifest;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Inputs Specification (Conforms to schemas/plugin.schema.yaml)
// ---------------------------------------------------------------------------

/// Input data constraints and metadata requirements validated against `plugin.schema.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputsSpec {
    /// Unit the plugin analyses, for example `image`.
    pub granularity: String,
    /// File types the plugin accepts.
    pub supported_mime_types: Vec<String>,
    /// Metadata the plugin needs.
    #[serde(default)]
    pub requires_metadata: Vec<String>,
    /// Metadata the plugin can use if present.
    #[serde(default)]
    pub optional_metadata: Vec<String>,
    /// Whether the plugin accepts an area of interest.
    #[serde(default)]
    pub supports_aoi: bool,
    /// Format of the area of interest, if accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_format: Option<String>,
}

// ---------------------------------------------------------------------------
// In-Memory Plugin Bundle & DTOs for IPC and Cross-Module Usage
// ---------------------------------------------------------------------------

/// In-memory bundle aggregating manifest, sub-contracts, and physical installation path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginBundle {
    /// Folder the plugin is installed in.
    pub install_path: PathBuf,
    /// The plugin manifest.
    pub manifest: PluginManifest,
    /// Parsed input requirements.
    pub inputs_spec: InputsSpec,
    /// Input requirements as written.
    pub inputs_raw: serde_json::Value,
    /// Parameter schema as written.
    pub parameters_raw: serde_json::Value,
    /// Output description as written.
    pub outputs_raw: serde_json::Value,
    /// Whether the item is enabled.
    pub enabled: bool,
    /// Result of the last health check.
    pub health_status: String,
    /// Parameter values the user saved.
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
    /// Id of the plugin that produces the output.
    pub from_plugin: String,
    /// Name of the output.
    pub artifact: String,
    /// Parameter that receives the output's path.
    pub path_param: String,
}

/// Lightweight summary DTO for UI lists, dropdowns, and cards (Modules 1, 3, 11).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginSummaryDto {
    /// Plugin id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Plugin version.
    pub version: String,
    /// Author.
    pub author: String,
    /// Category.
    pub category: String,
    /// Free-text description.
    pub description: String,
    /// Search tags.
    pub tags: Vec<String>,
    /// Runtime kind.
    pub runtime_type: String,
    /// Whether the item is enabled.
    pub enabled: bool,
    /// Result of the last health check.
    pub health_status: String,
    /// Outputs of other plugins this plugin reads.
    #[serde(default)]
    pub consumes: Vec<PluginConsumptionSummaryDto>,
}

/// Target descriptor specifying image characteristics for compatibility filtering.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TargetDescriptorDto {
    /// Unit the plugin analyses.
    pub granularity: String,
    /// MIME type of the file.
    pub mime_type: String,
    /// Whether the image has GPS coordinates.
    pub has_gps: bool,
    /// Whether the target has an altitude.
    pub has_altitude: bool,
    /// Whether an area of interest is set.
    pub has_aoi: bool,
    /// Whether the ground resolution is known.
    #[serde(default = "default_true")]
    pub has_resolution: bool,
}

fn default_true() -> bool {
    true
}

/// Fully resolved plugin bundle DTO delivered to frontend forms and modals.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginDetailsDto {
    /// The plugin manifest.
    pub manifest: PluginManifest,
    /// Parameter schema.
    pub parameters: serde_json::Value,
    /// Input requirements.
    pub inputs: serde_json::Value,
    /// Output description.
    pub outputs: serde_json::Value,
    /// Folder the plugin is installed in.
    pub install_path: String,
    /// Whether the item is enabled.
    pub enabled: bool,
    /// Parameter values the user saved.
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
}

/// Diagnostic health status response emitted by plugin entrypoint pre-flight checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthStatusDto {
    /// `healthy` or `unhealthy`.
    pub status: String,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Version the plugin reported.
    pub version: String,
    /// Extra details the plugin reported, if any.
    pub details: Option<serde_json::Value>,
    /// Error message, if the check failed.
    pub error: Option<String>,
}
