//! Berkas ini mendefinisikan Data Transfer Object (DTO / Struct IPC) untuk impor dan inspeksi citra ortomosaik.
//!
//! Daftar Struktur IPC DTO:
//! - `InstanceStatus`: Status instansi aplikasi (primer vs sekunder baca-saja).
//! - `GeotiffInspectionResult`: Hasil inspeksi awal header dan CRS berkas GeoTIFF sebelum impor.

use serde::{Deserialize, Serialize};

use super::ortho_metadata_struct::ImportBoundsPayload;

/// Status instansi aplikasi untuk visualisasi banner UI (primer vs sekunder baca-saja).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceStatus {
    pub is_primary: bool,
    pub is_read_only: bool,
}

/// Hasil inspeksi awal berkas GeoTIFF untuk tampilan UI Tab B sebelum impor dimulai.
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
