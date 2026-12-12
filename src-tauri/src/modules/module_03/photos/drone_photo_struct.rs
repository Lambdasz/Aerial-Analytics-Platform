//! Berkas ini berisi definisi struct metadata foto drone hasil ekstraksi EXIF.
//!
//! Komponen dan tipe data yang didefinisikan dalam berkas ini:
//! - `PhotoMetadata`: Struct metadata foto drone (ID, nama file, koordinat GPS, altitude AGL, heading derajat, thumbnail path).
//! - `DroneImageMetadata`: Type alias untuk kompatibilitas DTO foto drone ke frontend.

use serde::{Deserialize, Serialize};

/// Returns the default schema version (1) for drone photo records.
fn default_schema_version() -> u32 {
    1
}

/// Metadata foto drone riil yang diekstrak dari EXIF foto udara asli atau tabel `image` Modul 1.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PhotoMetadata {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_id: Option<String>,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub file_name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_agl: f64,
    pub heading_deg: f64,
    pub thumbnail_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Ground sample distance (m/px) estimated by Module 1 at import; the
    /// map footprint uses it before its assumed field of view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gsd_m: Option<f64>,
    pub created_at: String,
}

/// Type alias untuk kompatibilitas backward DTO DroneImageMetadata.
pub type DroneImageMetadata = PhotoMetadata;
