//! IPC and domain DTOs for Module 7 (Tree Detection & Counting).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Pixel-space bounding box of a detected tree crown (x right, y down).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TreeBBox {
    pub x_min: f64,
    pub y_min: f64,
    pub x_max: f64,
    pub y_max: f64,
}

/// WGS84 geographic coordinate of a tree crown center.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TreeGeoCoordinate {
    pub latitude: f64,
    pub longitude: f64,
}

/// One detected or manually added tree crown (Feature 1, 4, 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeDetectionItem {
    pub detection_id: String,
    pub bbox: TreeBBox,
    pub confidence: f64,
    pub center: TreeGeoCoordinate,
    pub area_m2: f64,
}

/// Measured stage timings in milliseconds (real backend / CUDA-synced measurements).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ExecutionTimingsDto {
    #[serde(default)]
    pub preprocess_time_ms: f64,
    #[serde(default)]
    pub model_load_time_ms: f64,
    #[serde(default)]
    pub inference_time_ms: f64,
    #[serde(default)]
    pub postprocess_time_ms: f64,
    #[serde(default)]
    pub total_time_ms: f64,
}

/// Georeference snapshot recorded by Module 7 for nadir pixel/WGS84 transforms.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoreferenceSnapshotDto {
    pub center: TreeGeoCoordinate,
    pub gsd_m: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: f64,
}

/// Aggregate tree counting and density statistics (Features 2, 3, 5, 6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeDetectionStatisticsDto {
    pub total_trees: usize,
    pub avg_confidence: f64,
    pub counted_at: String,
    pub density_value: f64,
    pub density_unit: String,
    pub area_m2: f64,
    pub removed_low_confidence: usize,
    pub threshold_used: f64,
    pub plot_id: Option<String>,
    pub trees_outside_area: usize,
}

/// Full execution metadata stored inside `plugin_output.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeDetectionMetadataDto {
    pub plugin_version: String,
    pub model_name: String,
    #[serde(default)]
    pub model_version: Option<String>,
    pub executed_at: String,
    pub device: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub cuda_available: bool,
    #[serde(default)]
    pub mixed_precision: bool,
    #[serde(default)]
    pub cache_hit: bool,
    #[serde(default)]
    pub cache_dir: Option<String>,
    #[serde(default)]
    pub fallback_reason: Option<String>,
    pub image_id: String,
    pub project_id: String,
    pub processing_time_s: f64,
    #[serde(default)]
    pub timings: ExecutionTimingsDto,
    #[serde(default)]
    pub georeference: Option<GeoreferenceSnapshotDto>,
    #[serde(default)]
    pub source_image_path: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Mirror of `plugin_output.json` produced by `plugins/tree_detection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreePluginOutputDoc {
    pub status: String,
    pub detections: Vec<TreeDetectionItem>,
    pub statistics: TreeDetectionStatisticsDto,
    pub geojson: String,
    pub metadata: TreeDetectionMetadataDto,
}

/// Summary row for a stored Module 7 run in the UI selector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDetectionRunSummary {
    pub id: String,
    pub image_id: String,
    pub image_filename: String,
    pub image_path: String,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub execution_id: String,
    pub tree_count: usize,
    pub tree_density: f64,
    pub tree_density_unit: String,
    pub analysis_area_m2: f64,
    pub avg_confidence: f64,
    pub confidence_threshold: f64,
    pub model_name: String,
    pub execution_status: String,
    pub execution_device: String,
    pub device_name: String,
    pub mixed_precision: bool,
    pub model_cache_hit: bool,
    pub total_time_ms: f64,
    pub preprocess_time_ms: f64,
    pub model_load_time_ms: f64,
    pub inference_time_ms: f64,
    pub postprocess_time_ms: f64,
    pub created_at: String,
    pub has_review: bool,
    pub plugin_output_path: Option<String>,
    pub tree_points_path: Option<String>,
    pub overlay_path: Option<String>,
    pub bounds: Option<[f64; 4]>,
}

/// Recorded audit entry for a saved GUI manual review (Feature 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTreeReviewRecord {
    pub reviewer_id: String,
    pub reviewed_at: String,
    pub note: Option<String>,
    pub removed_ids: Vec<String>,
    pub edited_ids: Vec<String>,
    pub added_ids: Vec<String>,
}

/// Full run detail loaded into the Module 7 two-panel workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDetectionRunDetail {
    pub summary: TreeDetectionRunSummary,
    pub detections: Vec<TreeDetectionItem>,
    pub statistics: TreeDetectionStatisticsDto,
    pub metadata: TreeDetectionMetadataDto,
    pub bounds: Option<[f64; 4]>,
    pub overlay_data_url: Option<String>,
    pub review: Option<SavedTreeReviewRecord>,
}

/// Editable fields for an existing detection (Feature 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEditPatch {
    pub detection_id: String,
    pub confidence: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub area_m2: f64,
}

/// A manually added tree placed via the interactive map (Feature 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualTreeAddition {
    #[serde(default)]
    pub detection_id: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub confidence: f64,
    #[serde(default)]
    pub area_m2: Option<f64>,
}

/// Request from the GUI to persist manual review corrections & density updates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTreeReviewRequest {
    pub image_id: String,
    #[serde(default)]
    pub session_id: Option<String>,
    pub execution_id: String,
    pub plugin_output_path: String,
    #[serde(default)]
    pub tree_points_path: Option<String>,
    #[serde(default)]
    pub overlay_path: Option<String>,
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub density_unit: Option<String>,
    #[serde(default)]
    pub remove_detection_ids: Vec<String>,
    #[serde(default)]
    pub edited_detections: Vec<TreeEditPatch>,
    #[serde(default)]
    pub manual_additions: Vec<ManualTreeAddition>,
    pub reviewer_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// Outcome returned to the UI after saving review corrections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTreeReviewResult {
    pub detail: TreeDetectionRunDetail,
    pub removed_count: usize,
    pub edited_count: usize,
    pub added_count: usize,
    pub overlay_updated: bool,
    pub map_layer_synced: bool,
}

/// Hardware, CUDA, Module 2 YAML GPU policy, and persistent model cache status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDetectionHardwareStatus {
    pub plugin_id: String,
    pub plugin_version: String,
    pub plugin_enabled: bool,
    pub plugin_healthy: bool,
    pub selected_device: String,
    pub cuda_available: bool,
    pub device_name: String,
    pub vram_mb: Option<u64>,
    pub fp16_supported: bool,
    pub torch_version: Option<String>,
    pub gpu_policy_support: String,
    pub gpu_policy_driver: Option<String>,
    pub fallback_reason: Option<String>,
    pub model_cache_status: String,
    pub model_cache_dir: Option<String>,
    pub model_cache_size_mb: Option<f64>,
    pub model_cache_sha256_prefix: Option<String>,
    pub model_cache_error: Option<String>,
    pub error: Option<String>,
}

/// Export format options for Module 7 results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeExportFormat {
    GeoJson,
    Json,
    Csv,
}

/// Result returned when exporting Module 7 detections/metrics to disk or preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeExportResult {
    pub file_path: Option<String>,
    pub format: TreeExportFormat,
    pub record_count: usize,
    pub preview_text: Option<String>,
}

/// Raw stored result row read from SQLite before transformation.
#[derive(Debug, Clone)]
pub struct StoredTreeRunRow {
    pub id: String,
    pub image_id: String,
    pub image_path: String,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub execution_id: String,
    pub metrics: Value,
    pub artifacts: Value,
    pub created_at: String,
}
