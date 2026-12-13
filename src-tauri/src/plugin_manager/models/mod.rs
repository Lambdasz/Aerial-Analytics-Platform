mod contract;
mod execution;
mod registry_dto;
mod state_store;

#[cfg(test)]
mod tests;

pub use crate::plugin_manager::payload::ImageMetadata;

pub(crate) use contract::extract_parameters_slice;
pub use contract::{
    PluginArtifactConsumption, PluginAsset, PluginExecutionConfig, PluginGpuConfig, PluginManifest,
    PluginMetadata, PluginRuntime, UnifiedPluginContract,
};

pub use execution::{ExecutionPayload, ExecutionTarget, StandardJobResultDto, VerifiedArtifactDto};

pub use registry_dto::{
    HealthStatusDto, InputsSpec, PluginBundle, PluginConsumptionSummaryDto, PluginDetailsDto,
    PluginSummaryDto, TargetDescriptorDto,
};

pub(crate) use state_store::{is_valid_plugin_id, STATE_FILE};
pub use state_store::{CachedHealthcheck, PluginStateRecord, PluginStateStore, PluginStats};

impl Default for PluginStateStore {
    fn default() -> Self {
        Self {
            schema_version: 1,
            updated_at: chrono::Utc::now().to_rfc3339(),
            plugins: std::collections::HashMap::new(),
        }
    }
}
