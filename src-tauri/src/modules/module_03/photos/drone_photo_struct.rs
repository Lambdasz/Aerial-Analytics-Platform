//! Struct definitions for drone photo metadata extracted from EXIF.
//!
//! Components and data types defined in this file:
//! - `PhotoMetadata`: Drone photo metadata struct (ID, file name, GPS coordinates, AGL altitude, heading in degrees, thumbnail path).

use serde::{Deserialize, Serialize};

/// Returns the default schema version (1) for drone photo records.
fn default_schema_version() -> u32 {
    1
}

/// Real drone photo metadata extracted from aerial photo EXIF or Module 1's `image` table.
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
    /// How Module 1 estimated [`Self::gsd_m`] (`"focal_35mm"`, `"hfov_assumed"`,
    /// `"gps_altitude_msl"`, or `"unavailable"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gsd_source: Option<String>,
    /// The photo's north-up footprint `[min_lon, min_lat, max_lon, max_lat]`
    /// from [`aap_geo::photo_bounds`], the box plugins receive as
    /// `image_bounds` / `metadata.bounds`. Derived on read, never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint_bounds: Option<[f64; 4]>,
    pub created_at: String,
}

impl PhotoMetadata {
    /// The record with [`Self::footprint_bounds`] filled from its position,
    /// pixel size, GSD and altitude (a zero altitude means unknown). Pure.
    pub fn with_footprint(self) -> Self {
        let footprint_bounds = aap_geo::photo_bounds(&aap_geo::FootprintInput {
            lat: Some(self.latitude),
            lon: Some(self.longitude),
            width_px: self.width,
            height_px: self.height,
            gsd_m: self.gsd_m,
            altitude_m: Some(self.altitude_agl),
        });
        Self {
            footprint_bounds,
            ..self
        }
    }
}
