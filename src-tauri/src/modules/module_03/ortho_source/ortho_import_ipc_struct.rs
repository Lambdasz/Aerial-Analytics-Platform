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
    pub is_primary: bool,
    pub is_read_only: bool,
}

/// Initial GeoTIFF file inspection result for the Tab B UI before import begins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeotiffInspectionResult {
    pub file_path: String,
    pub filename: String,
    pub file_size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    pub has_alpha: bool,
    pub compression: String,
    pub has_georeference: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crs_code: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crs_name: Option<String>,
    pub is_crs_supported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_bounds: Option<ImportBoundsPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}
