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
    /// Western bound in degrees longitude.
    pub west: f64,
    /// Southern bound in degrees latitude.
    pub south: f64,
    /// Eastern bound in degrees longitude.
    pub east: f64,
    /// Northern bound in degrees latitude.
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
    /// Job id.
    pub job_id: String,
    /// "running", "completed", "failed", "cancelled", "interrupted"
    pub status: String,
    /// Active stage: "validasi", "salin_asli", "dekompresi", "resampling", "loop_adaptif", "registrasi", "selesai"
    pub stage: String,
    /// Progress from 0 to 100.
    pub progress_percent: f64,
    /// Latest progress message.
    pub message: String,
    /// Creation time (RFC 3339).
    pub created_at: String,
    /// Last update time (RFC 3339).
    pub updated_at: String,
    /// Error message when the job failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Id of the imported image once the job has finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_image_id: Option<String>,
}

/// Drone camera EXIF metadata summary (single camera position point only, not a bounding box).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExifSummary {
    /// Camera manufacturer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_make: Option<String>,
    /// Camera model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    /// Capture time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at: Option<String>,
    /// Latitude of the camera position in decimal degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_latitude: Option<f64>,
    /// Longitude of the camera position in decimal degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_longitude: Option<f64>,
    /// Height above ground level, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_altitude_agl_m: Option<f64>,
}

/// Technical details of a GeoTIFF file processed in Option B.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TiffTechnicalDetails {
    /// Number of bands.
    pub bands: u32,
    /// Bits per sample.
    pub bit_depth: u32,
    /// Sample format, for example unsigned integer or floating point.
    pub sample_format: String,
    /// Compression scheme.
    pub compression: String,
    /// Data layout: strips or tiles.
    pub layout: String,
    /// Width and height of one strip or tile, in pixels.
    pub chunk_dimensions: [u32; 2],
    /// Number of strips or tiles.
    pub total_chunks: u64,
    /// Planar configuration (chunky or planar).
    pub planar_configuration: String,
    /// Photometric interpretation, for example RGB.
    pub photometric_interpretation: String,
    /// Whether the image has an alpha band.
    pub has_alpha: bool,
    /// No-data value, if declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodata_value: Option<f64>,
    /// Software that wrote the file, if recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
}

/// Coordinate bounds source info for `TechnicalMetadata` archived in the SQLite `ortho_image` table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BoundsMetadata {
    /// Southern bound in degrees latitude.
    pub south: f64,
    /// Western bound in degrees longitude.
    pub west: f64,
    /// Northern bound in degrees latitude.
    pub north: f64,
    /// Eastern bound in degrees longitude.
    pub east: f64,
    /// "world_file", "sidecar_json", "geotiff", "manual"
    pub source: String,
}

/// Detailed technical metadata stored in the `technical_metadata` column of the SQLite `ortho_image` table.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TechnicalMetadata {
    /// Version of this metadata layout.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Id of the stored image.
    pub image_id: String,
    /// "A" or "B"
    pub import_mode: String,
    /// Format of the source file.
    pub source_format: String,
    /// File name of the source file.
    pub source_filename: String,
    /// Width and height of the source image, in pixels.
    pub source_dimensions: [u32; 2],
    /// Width and height of the display copy, in pixels.
    pub display_dimensions: [u32; 2],
    /// Size of the source file in bytes.
    pub source_file_size_bytes: u64,
    /// Size of the display copy in bytes.
    pub display_file_size_bytes: u64,
    /// Format of the display copy.
    pub display_format: String,
    /// Geographic bounds and where they came from.
    pub bounds: BoundsMetadata,
    /// Coordinate reference system of the source.
    pub source_crs: String,
    /// Camera EXIF summary, when the source has EXIF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif_summary: Option<ExifSummary>,
    /// GeoTIFF details, for mode B imports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiff_technical_details: Option<TiffTechnicalDetails>,
    /// Import time (RFC 3339).
    pub imported_at: String,
    /// Warnings raised during import.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Metadata for an image stored in atomic storage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoredImageMetadata {
    /// Version of this metadata layout.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Image id.
    #[serde(default)]
    pub id: String,
    /// Project the image belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// File name.
    pub filename: String,
    /// Image category.
    pub category: ImageCategory,
    /// File extension.
    pub extension: String,
    /// Path of the stored file.
    pub file_path: String,
    /// Size of the stored file in bytes.
    pub size_bytes: u64,
    /// Width and height in pixels, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[u32; 2]>,
    /// Path of the thumbnail, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    /// South-west and north-east corners as `[lat, lon]` pairs, if georeferenced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[[f64; 2]; 2]>,
    /// Width divided by height, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Size of the display copy in bytes, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_size_bytes: Option<u64>,
    /// Width and height of the display copy, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_dimensions: Option<[u32; 2]>,
    /// Warnings raised during import, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
    /// Import time (RFC 3339), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<String>,
    /// Last update time (RFC 3339), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// True when the stored file could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_corrupted: Option<bool>,
}

/// Parameters for updating orthomosaic image metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UpdateOrthoImagePayload {
    /// Id of the image to update.
    pub id: String,
    /// New file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// New western bound in degrees longitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub west: Option<f64>,
    /// New southern bound in degrees latitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub south: Option<f64>,
    /// New eastern bound in degrees longitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub east: Option<f64>,
    /// New northern bound in degrees latitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north: Option<f64>,
}

/// Summary of cascade deletion impact for an orthomosaic image.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeleteOrthoSummary {
    /// Id of the deleted image.
    pub id: String,
    /// Whether the image file was deleted.
    pub image_deleted: bool,
    /// Whether its map layer was deleted.
    pub layer_deleted: bool,
}

/// Returns the default schema version (1) for stored orthomosaic metadata.
fn default_schema_version() -> u32 {
    1
}
