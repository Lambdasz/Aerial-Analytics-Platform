//! Pure plugin registry index, compatibility predicates, and path safety checks.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use std::collections::HashMap;
use std::path::Path;

use super::super::error::PluginError;
use super::super::models::{
    InputsSpec, PluginBundle, PluginDetailsDto, PluginSummaryDto, TargetDescriptorDto,
};

/// In-memory storage for discovered and validated plugin bundles.
#[derive(Debug, Default, Clone)]
pub struct PluginRegistry {
    pub plugins: HashMap<String, PluginBundle>,
}

impl PluginRegistry {
    /// Creates an empty [`PluginRegistry`].
    ///
    /// # Purity
    /// Pure constructor; allocates no external resources and performs no I/O.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a validated plugin bundle into the in-memory registry.
    ///
    /// # Purity
    /// Pure in-memory state transition on `&mut self`; performs no I/O or external side effects.
    pub fn register(&mut self, bundle: PluginBundle) {
        self.plugins
            .insert(bundle.manifest.metadata.id.clone(), bundle);
    }

    /// Updates the active/inactive status of a plugin.
    ///
    /// # Purity
    /// Pure in-memory state transition on `&mut self`; performs no I/O or persistence.
    pub fn set_status(&mut self, plugin_id: &str, enabled: bool) -> Result<(), PluginError> {
        let bundle = self
            .plugins
            .get_mut(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        bundle.enabled = enabled;
        Ok(())
    }

    /// Returns a list of summaries for all registered plugins.
    ///
    /// # Purity
    /// Pure read-only iterator projection over `self.plugins`; no I/O, allocation overhead, or mutation.
    ///
    /// # Complexity
    /// Time and Space: `O(n)` where `n` is the number of registered bundles.
    pub fn get_summaries(&self) -> Vec<PluginSummaryDto> {
        self.plugins
            .values()
            .map(PluginBundle::to_summary)
            .collect()
    }

    /// Resolves and returns full contract schemas and details for a specific plugin.
    ///
    /// # Purity
    /// Pure read-only lookup and DTO projection; performs no I/O or mutation.
    pub fn get_details(&self, plugin_id: &str) -> Option<PluginDetailsDto> {
        self.plugins.get(plugin_id).map(|bundle| PluginDetailsDto {
            manifest: bundle.manifest.clone(),
            parameters: bundle.parameters_raw.clone(),
            inputs: if bundle.inputs_raw.is_null() {
                serde_json::to_value(&bundle.inputs_spec).unwrap_or_default()
            } else {
                bundle.inputs_raw.clone()
            },
            outputs: bundle.outputs_raw.clone(),
            install_path: bundle.install_path.to_string_lossy().into_owned(),
            enabled: bundle.enabled,
            custom_parameters: bundle.custom_parameters.clone(),
        })
    }

    /// Queries plugins compatible with the provided geospatial target.
    ///
    /// # Purity
    /// Pure read-only iterator filter/map over `self.plugins`; no I/O or mutation.
    ///
    /// # Complexity
    /// Time: `O(n * c)` where `n` is registered bundles and `c` is per-bundle compatibility checks;
    /// Space: `O(k)` for `k <= n` matching summaries.
    pub fn query_compatible(&self, target: &TargetDescriptorDto) -> Vec<PluginSummaryDto> {
        self.plugins
            .values()
            .filter(|bundle| bundle.enabled && is_compatible(&bundle.inputs_spec, target))
            .map(PluginBundle::to_summary)
            .collect()
    }
}

/// Pure predicate to check if a plugin's input specification is compatible with a given target.
///
/// Evaluates MIME type match, granularity match, AOI support, and all metadata requirements (GPS, Altitude).
///
/// # Purity
/// Pure deterministic predicate over immutable references; zero I/O, zero side effects.
///
/// # Complexity
/// Time: `O(m + r)` across `m` supported MIME types and `r` required metadata keys; Space: `O(1)`.
pub fn is_compatible(spec: &InputsSpec, target: &TargetDescriptorDto) -> bool {
    let mime_match = spec
        .supported_mime_types
        .iter()
        .any(|m| m.eq_ignore_ascii_case(&target.mime_type));
    let granularity_match = spec.granularity.eq_ignore_ascii_case(&target.granularity);
    let aoi_valid = !target.has_aoi || spec.supports_aoi;
    let metadata_valid = spec.requires_metadata.iter().all(|req| {
        if req.eq_ignore_ascii_case("gps") {
            target.has_gps
        } else if req.eq_ignore_ascii_case("altitude") {
            target.has_altitude
        } else if req.eq_ignore_ascii_case("resolution") {
            target.has_resolution
        } else {
            false
        }
    });

    mime_match && granularity_match && aoi_valid && metadata_valid
}

/// Checks whether a path string is a safe relative path that does not escape its parent sandbox.
///
/// # Purity
/// Pure lexical path inspection; performs no filesystem stat or canonicalization I/O.
pub(crate) fn is_safe_relative_path(p: &str) -> bool {
    let path = Path::new(p);
    if path.is_absolute() {
        return false;
    }
    !path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::Prefix(_)
        )
    })
}
