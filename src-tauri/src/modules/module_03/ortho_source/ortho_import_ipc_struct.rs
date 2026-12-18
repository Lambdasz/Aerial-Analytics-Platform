//! Data Transfer Objects (IPC DTO structs) for importing and inspecting orthomosaic imagery.
//!
//! IPC DTO Structs:
//! - `InstanceStatus`: Application instance status (primary vs. read-only secondary).
//! - `GeotiffInspectionResult`: Initial GeoTIFF header and CRS inspection result prior to import.

use serde::{Deserialize, Serialize};

use super::ortho_metadata_struct::ImportBoundsPayload;

/// Application instance status for UI banner display (primary vs. read-only secondary).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceStatus {
    /// Whether this is the first running instance of the app.
    pub is_primary: bool,
    /// Whether this instance may only read data.
    pub is_read_only: bool,
}

/// Initial GeoTIFF file inspection result for the Tab B UI before import begins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeotiffInspectionResult {
    /// Path of the file.
    pub file_path: String,
    /// File name.
    pub filename: String,
    /// File size in bytes.
    pub file_size_bytes: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bits per sample.
    pub bit_depth: u32,
    /// Whether the image has an alpha band.
    pub has_alpha: bool,
    /// Name of the compression scheme.
    pub compression: String,
    /// Whether the file has georeferencing.
    pub has_georeference: bool,
    /// EPSG code of the coordinate system, if found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crs_code: Option<u32>,
    /// Name of the coordinate system, if found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crs_name: Option<String>,
    /// Whether the coordinate system is supported.
    pub is_crs_supported: bool,
    /// Bounds read from the file, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_bounds: Option<ImportBoundsPayload>,
    /// Stable error code, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// Error message, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}
