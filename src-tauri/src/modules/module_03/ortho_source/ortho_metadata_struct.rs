//! Metadata data structures and core entities for orthomosaic and raster imagery.
//!
//! Data Types & Structs:
//! - `ImageCategory`: Image category enum (`Ortho`, `Raster`, `Tiff`).
//! - `ImportBoundsPayload`: Manual bounding box parameters (west, south, east, north).
//! - `ImportDualModePayload`: Flexible payload for Option A (image+georef) and Option B (GeoTIFF) import modes.
//! - `BoundsMetadata`: WGS84 geographic boundary coordinate metadata.
//! - `TechnicalMetadata`: Technical image metadata (dimensions, format, file sizes, bounds, CRS).
//! - `StoredImageMetadata`: Complete stored image entity in `map_storage/images/`.
//! - `UpdateOrthoImagePayload`: Parameters for updating an image's layer name or bounds.
//! - `JobRecord`: Progress tracking structure for asynchronous background import jobs.
//! - `DeleteOrthoSummary`: Summary of image cascade dependencies prior to deletion.

use serde::{Deserialize, Serialize};

/// Image categories supported by the storage system.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ImageCategory {
    /// Georeferenced Orthomosaic Image (WGS84)
    #[serde(rename = "ortho")]
    Ortho,
    /// Standard Raster Image
    #[serde(rename = "raster")]
    Raster,
    /// Backward-compatibility fallback for legacy entities
    #[serde(rename = "tiff")]
    Tiff,
}

/// Manual bounding box coordinate parameters for image import.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportBoundsPayload {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

/// Dual-mode image import payload (Option A: Image + Metadata, Option B: TIFF -> Conversion).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportDualModePayload {
    /// Import mode: "A" (Image + Metadata) or "B" (TIFF -> Conversion)
    pub mode: String,
    /// Source file path on local disk
    pub file_path: String,
    /// Whether to save the original file to images/{id}/ (default true for Option A, false for Option B)
    #[serde(default)]
    pub save_original: bool,
    /// Manual bounding box coordinates if no world file / GeoKeys are available
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_bounds: Option<ImportBoundsPayload>,
    /// Optional custom filename provided by the user
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_filename: Option<String>,
    /// Module 1 project ID owning this orthomosaic image
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// Import job status and record stored in the SQLite `import_job` table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JobRecord {
    pub job_id: String,
    /// "running", "completed", "failed", "cancelled", "interrupted"
    pub status: String,
    /// Active stage: "validasi", "salin_asli", "dekompresi", "resampling", "loop_adaptif", "registrasi", "selesai"
    pub stage: String,
    pub progress_percent: f64,
    pub message: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_image_id: Option<String>,
}

/// Drone camera EXIF metadata summary (single camera position point only, not a bounding box).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExifSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_make: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_latitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_longitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_altitude_agl_m: Option<f64>,
}

/// Technical details of a GeoTIFF file processed in Option B.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TiffTechnicalDetails {
    pub bands: u32,
    pub bit_depth: u32,
    pub sample_format: String,
    pub compression: String,
    pub layout: String,
    pub chunk_dimensions: [u32; 2],
    pub total_chunks: u64,
    pub planar_configuration: String,
    pub photometric_interpretation: String,
    pub has_alpha: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodata_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
}

/// Coordinate bounds source info for `TechnicalMetadata` archived in the SQLite `ortho_image` table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BoundsMetadata {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
    /// "world_file", "sidecar_json", "geotiff", "manual"
    pub source: String,
}

/// Detailed technical metadata stored in the `technical_metadata` column of the SQLite `ortho_image` table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TechnicalMetadata {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub image_id: String,
    /// "A" or "B"
    pub import_mode: String,
    pub source_format: String,
    pub source_filename: String,
    pub source_dimensions: [u32; 2],
    pub display_dimensions: [u32; 2],
    pub source_file_size_bytes: u64,
    pub display_file_size_bytes: u64,
    pub display_format: String,
    pub bounds: BoundsMetadata,
    pub source_crs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif_summary: Option<ExifSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiff_technical_details: Option<TiffTechnicalDetails>,
    pub imported_at: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Metadata for an image stored in atomic storage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoredImageMetadata {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub filename: String,
    pub category: ImageCategory,
    pub extension: String,
    pub file_path: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[[f64; 2]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_dimensions: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_corrupted: Option<bool>,
}

/// Parameters for updating orthomosaic image metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UpdateOrthoImagePayload {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub west: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub south: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub east: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north: Option<f64>,
}

/// Summary of cascade deletion impact for an orthomosaic image.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeleteOrthoSummary {
    pub id: String,
    pub image_deleted: bool,
    pub layer_deleted: bool,
}

/// Returns the default schema version (1) for stored orthomosaic metadata.
fn default_schema_version() -> u32 {
    1
}
