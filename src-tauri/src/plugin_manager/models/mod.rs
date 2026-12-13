mod contract;
mod execution;
mod registry_dto;
mod state_store;

#[cfg(test)]
mod tests;

pub use crate::plugin_manager::payload::ImageMetadata;

pub(crate) use contract::extract_parameters_slice;
pub use contract::{
    PluginAsset, PluginExecutionConfig, PluginGpuConfig, PluginManifest, PluginMetadata,
    PluginRuntime, UnifiedPluginContract,
};

pub use execution::{ExecutionPayload, ExecutionTarget, StandardJobResultDto, VerifiedArtifactDto};

pub use registry_dto::{
    HealthStatusDto, InputsSpec, PluginBundle, PluginDetailsDto, PluginSummaryDto,
    TargetDescriptorDto,
};

pub(crate) use state_store::is_valid_plugin_id;
pub use state_store::{
    CachedHealthcheck, PluginSource, PluginStateRecord, PluginStateStore, PluginStats,
};

impl Default for PluginStateStore {
    fn default() -> Self {
        Self {
            schema_version: 1,
            updated_at: chrono::Utc::now().to_rfc3339(),
            plugins: std::collections::HashMap::new(),
        }
    }
}
