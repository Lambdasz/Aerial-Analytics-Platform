use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use crate::plugin_manager::payload::ImageMetadata;

// ---------------------------------------------------------------------------
// Plugin Manifest Definition (Conforms to schemas/plugin.schema.json)
// ---------------------------------------------------------------------------

/// Metadata describing plugin identity, author, version, and categorization.
///
/// Corresponds to the `metadata` block in `manifest.json` conforming to `plugin.schema.json`.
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

/// Canonical plugin manifest model strictly validated against `plugin.schema.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    #[serde(default, rename = "$schema")]
    pub schema: Option<String>,
    pub manifest_version: u32,
    pub metadata: PluginMetadata,
    pub runtime: PluginRuntime,
    #[serde(default)]
    pub parameters: String, // relative path to parameters.json
    #[serde(default)]
    pub inputs: String, // relative path to inputs.json
    #[serde(default)]
    pub outputs: String, // relative path to outputs.json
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
    #[allow(dead_code)] // Wired into registry/lifecycle in Tasks 3–4
    pub(crate) fn from_contract(contract: &UnifiedPluginContract) -> Self {
        Self {
            schema: contract.schema.clone(),
            manifest_version: contract.manifest_version,
            metadata: contract.metadata.clone(),
            runtime: contract.runtime.clone(),
            parameters: String::new(),
            inputs: String::new(),
            outputs: String::new(),
            execution: contract.execution.clone(),
        }
    }
}

/// Extracts the parameter definition slice from either a bare array `[...]` (unified `plugin.yaml`)
/// or a wrapped `{ "parameters": [...] }` object (legacy `parameters.json`).
///
/// # Purity
/// Pure deterministic reference inspection; zero I/O, zero allocations.
#[allow(dead_code)] // Wired into lifecycle_core/registry in Tasks 3–4
pub(crate) fn extract_parameters_slice(raw: &serde_json::Value) -> Option<&[serde_json::Value]> {
    if let Some(arr) = raw.as_array() {
        Some(arr.as_slice())
    } else {
        raw.get("parameters")?.as_array().map(Vec::as_slice)
    }
}

// ---------------------------------------------------------------------------
// Inputs Specification (Conforms to schemas/inputs.schema.json)
// ---------------------------------------------------------------------------

/// Input data constraints and metadata requirements validated against `inputs.schema.json`.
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
// Execution Payload & Result (Conforms to schemas/execution_payload.schema.json
// and schemas/execution_result.schema.json)
// ---------------------------------------------------------------------------

/// Target image descriptor within an `ExecutionPayload`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionTarget {
    /// Matches `inputs.json` granularity: `"single_image"`, `"batch"`, etc.
    pub granularity: String,
    /// Absolute filesystem path to the source image.
    pub image_path: String,
    /// MIME type of the image.
    pub mime_type: String,
    /// Optional decoded metadata (resolution, GPS, altitude, timestamp).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

/// Internal payload written to disk and passed to the plugin via `--input`.
///
/// Matches the `execution_payload.schema.json` canonical schema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionPayload {
    pub execution_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Absolute path to the sandboxed output directory.
    pub output_dir: String,
    pub target: ExecutionTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aoi: Option<serde_json::Value>,
    pub parameters: HashMap<String, serde_json::Value>,
}

/// A single verified artifact produced by the plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VerifiedArtifactDto {
    /// Absolute path to the file on physical disk (already verified to exist).
    pub file_path: String,
    /// MIME type: `"image/png"`, `"application/geo+json"`, `"image/tiff"`, `"text/csv"`.
    pub format: String,
    /// Georeferenced bounding box `[min_lon, min_lat, max_lon, max_lat]` for GIS projection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Vec<f64>>,
}

/// Full analytical output — delivered to Modules 3, 5, 6, 7, 9, 10, 11.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StandardJobResultDto {
    /// Matches the `job_id` of the originating request.
    pub job_id: String,
    /// Wall-clock duration of the subprocess in milliseconds.
    pub execution_time_ms: u64,
    /// Exit status: `"success"` | `"warning"` | `"failure"`.
    pub status: String,
    /// Scalar metrics for dashboards (e.g. `{"vegetation_coverage_pct": 68.4}`).
    pub metrics: HashMap<String, serde_json::Value>,
    /// Verified artifact descriptors with layer visualization hints.
    pub artifacts: HashMap<String, VerifiedArtifactDto>,
    /// Diagnostic message if `status` is `"failure"` or `"warning"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Plugin State Persistence Models (plugin_state.json)
// ---------------------------------------------------------------------------

/// Origin source classification of an installed plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PluginSource {
    /// Shipped with core platform (cannot be uninstalled).
    Builtin,
    /// Uploaded as a `.zip` archive by the user.
    User,
}

impl PluginSource {
    /// Maps a bundle source label (`"user"` vs `"builtin"`) to [`PluginSource`].
    ///
    /// # Purity
    /// Pure deterministic mapping over `&str`.
    ///
    /// # Complexity
    /// Time and Space: `O(1)`.
    pub(crate) fn from_label(label: &str) -> Self {
        if label == "user" {
            Self::User
        } else {
            Self::Builtin
        }
    }
}

/// Cached result of the most recent pre-flight dependency health check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedHealthcheck {
    pub status: String,     // "healthy" | "unhealthy"
    pub checked_at: String, // ISO 8601
    #[serde(default)]
    pub message: Option<String>,
}

/// Cumulative execution metrics and last-run timestamp tracked per plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginStats {
    #[serde(default)]
    pub execution_count: u64,
    #[serde(default)]
    pub last_executed_at: Option<String>,
}

/// Operational state record stored per plugin in `plugin_state.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateRecord {
    pub version: String,
    pub source: PluginSource,
    pub enabled: bool,
    pub installed_at: String,
    #[serde(default)]
    pub last_healthcheck: Option<CachedHealthcheck>,
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
    #[serde(default)]
    pub stats: PluginStats,
}

/// Canonical root state store atomically persisted to `plugin_state.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateStore {
    pub schema_version: u32,
    pub updated_at: String,
    pub plugins: HashMap<String, PluginStateRecord>,
}

impl Default for PluginStateStore {
    fn default() -> Self {
        Self {
            schema_version: 1,
            updated_at: chrono::Utc::now().to_rfc3339(),
            plugins: HashMap::new(),
        }
    }
}

/// Pure predicate validating plugin identifier format matching `^[a-z0-9-_]+$`.
///
/// # Purity
/// Pure deterministic predicate over `&str`; zero I/O, zero allocations, zero side effects.
pub(crate) fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl PluginStateRecord {
    /// Constructs a fresh [`PluginStateRecord`] with empty parameters, stats, and no cached health check.
    ///
    /// # Purity
    /// Pure constructor; reads no clock and performs no I/O (`installed_at` is passed explicitly).
    pub(crate) fn new_default(
        version: &str,
        source: PluginSource,
        enabled: bool,
        installed_at: &str,
    ) -> Self {
        Self {
            version: version.to_string(),
            source,
            enabled,
            installed_at: installed_at.to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({}),
            stats: PluginStats::default(),
        }
    }
}

impl PluginStateStore {
    /// Returns a cloned [`PluginStateStore`] with `updated_at = now_iso` and the entry for
    /// `plugin_id` inserted via `default_fn` (when absent) and updated via `update_fn`.
    ///
    /// # Purity
    /// Pure immutable state transition; clones `&self` without mutating the caller's store
    /// and performs no I/O or clock access.
    ///
    /// # Complexity
    /// Time and Space: `O(s)` to clone `s` stored plugin records (`O(1)` average hash upsert).
    pub(crate) fn with_updated_record(
        &self,
        plugin_id: &str,
        now_iso: &str,
        default_fn: impl FnOnce() -> PluginStateRecord,
        update_fn: impl FnOnce(&mut PluginStateRecord),
    ) -> Self {
        let mut next_store = self.clone();
        next_store.updated_at = now_iso.to_string();
        let record = next_store
            .plugins
            .entry(plugin_id.to_string())
            .or_insert_with(default_fn);
        update_fn(record);
        next_store
    }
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
    pub source: String,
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
            source: self.source.clone(),
            health_status: self.health_status.clone(),
        }
    }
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
    pub source: String,
    pub health_status: String,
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

// ---------------------------------------------------------------------------
// Bridge: Core Drone EXIF Metadata -> Plugin Execution Target
// ---------------------------------------------------------------------------

/// Converts Module 1's decoded drone EXIF metadata into the `target` block of an
/// `ExecutionPayload` (see `ExecutionTarget`, defined above in this module).
///
/// **Pure function** — no filesystem I/O, no mutation. `TryFrom` (not `From`) because
/// `exif.format` is optional; a missing/unrecognized format has no valid MIME mapping
/// and must be surfaced as an explicit error rather than defaulted silently.
impl TryFrom<(&Path, &crate::models::ImageMetadata)> for ExecutionTarget {
    type Error = String;

    fn try_from(
        (image_path, exif): (&Path, &crate::models::ImageMetadata),
    ) -> Result<Self, String> {
        let mime_type = match exif.format {
            Some(crate::models::ImageFormat::Jpeg) => "image/jpeg",
            Some(crate::models::ImageFormat::Dng) => "image/tiff",
            None => {
                return Err(
                    "Image format is unknown; cannot determine MIME type for execution target"
                        .to_string(),
                )
            }
        };

        let mut meta = serde_json::Map::new();

        if let (Some(w), Some(h)) = (exif.width, exif.height) {
            meta.insert("resolution".to_string(), serde_json::json!([w, h]));
        }

        if let (Some(lat), Some(lon)) = (exif.gps_latitude, exif.gps_longitude) {
            meta.insert(
                "gps".to_string(),
                serde_json::json!({
                    "lat": lat,
                    "lon": lon,
                }),
            );
        }

        if let Some(alt) = exif.gps_altitude_m.or(exif.absolute_altitude_m) {
            meta.insert("altitude".to_string(), serde_json::json!(alt));
        }

        if let Some(dt) = exif.date_time_original {
            meta.insert(
                "timestamp".to_string(),
                serde_json::json!(dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            );
        }

        let metadata_val = if meta.is_empty() {
            None
        } else {
            Some(serde_json::Value::Object(meta))
        };

        Ok(ExecutionTarget {
            granularity: "single_image".to_string(),
            image_path: image_path.to_string_lossy().into_owned(),
            mime_type: mime_type.to_string(),
            metadata: metadata_val,
        })
    }
}

#[cfg(test)]
mod exif_bridge_tests {
    use super::ExecutionTarget;
    use crate::models::{ImageFormat, ImageMetadata};
    use std::path::Path;

    #[test]
    fn jpeg_exif_maps_to_image_jpeg_target() {
        let exif = ImageMetadata {
            format: Some(ImageFormat::Jpeg),
            width: Some(4000),
            height: Some(3000),
            gps_latitude: Some(-7.25),
            gps_longitude: Some(112.75),
            gps_altitude_m: Some(120.5),
            ..Default::default()
        };
        let path = Path::new("/data/images/drone_01.jpg");

        let target = ExecutionTarget::try_from((path, &exif)).unwrap();

        assert_eq!(target.granularity, "single_image");
        assert_eq!(target.image_path, "/data/images/drone_01.jpg");
        assert_eq!(target.mime_type, "image/jpeg");
        let meta = target.metadata.expect("metadata should be present");
        assert_eq!(meta["resolution"], serde_json::json!([4000, 3000]));
        assert_eq!(meta["gps"]["lat"], -7.25);
        assert_eq!(meta["gps"]["lon"], 112.75);
        assert_eq!(meta["altitude"], 120.5);
    }

    #[test]
    fn dng_exif_maps_to_image_tiff_target() {
        let exif = ImageMetadata {
            format: Some(ImageFormat::Dng),
            ..Default::default()
        };
        let path = Path::new("/data/images/drone_02.dng");

        let target = ExecutionTarget::try_from((path, &exif)).unwrap();

        assert_eq!(target.mime_type, "image/tiff");
    }

    #[test]
    fn missing_format_is_rejected_explicitly() {
        let exif = ImageMetadata {
            format: None,
            ..Default::default()
        };
        let path = Path::new("/data/images/unknown.bin");

        let result = ExecutionTarget::try_from((path, &exif));

        assert!(result.is_err());
    }
}

#[cfg(test)]
mod state_store_tests {
    use super::{is_valid_plugin_id, PluginSource, PluginStateRecord, PluginStateStore};
    use std::collections::HashMap;

    #[test]
    fn is_valid_plugin_id_valid_and_invalid() {
        assert!(is_valid_plugin_id("rgb-veg_01"));
        assert!(!is_valid_plugin_id(""));
        assert!(!is_valid_plugin_id("InvalidUpper"));
        assert!(!is_valid_plugin_id("../escape"));
    }

    #[test]
    fn with_updated_record_inserts_updates_and_preserves_original() {
        let initial = PluginStateStore {
            schema_version: 1,
            updated_at: "2026-11-01T00:00:00Z".to_string(),
            plugins: HashMap::new(),
        };

        let inserted = initial.with_updated_record(
            "demo-plugin",
            "2026-11-02T00:00:00Z",
            || {
                PluginStateRecord::new_default(
                    "1.0.0",
                    PluginSource::User,
                    true,
                    "2026-11-02T00:00:00Z",
                )
            },
            |_| {},
        );
        assert!(initial.plugins.is_empty());
        assert_eq!(inserted.updated_at, "2026-11-02T00:00:00Z");
        assert_eq!(inserted.plugins["demo-plugin"].version, "1.0.0");

        let updated = inserted.with_updated_record(
            "demo-plugin",
            "2026-11-03T00:00:00Z",
            || {
                PluginStateRecord::new_default(
                    "2.0.0",
                    PluginSource::Builtin,
                    false,
                    "2026-11-03T00:00:00Z",
                )
            },
            |rec| rec.enabled = false,
        );
        assert!(inserted.plugins["demo-plugin"].enabled);
        assert!(!updated.plugins["demo-plugin"].enabled);
        assert_eq!(
            updated.plugins["demo-plugin"].installed_at,
            "2026-11-02T00:00:00Z"
        );
    }
}
