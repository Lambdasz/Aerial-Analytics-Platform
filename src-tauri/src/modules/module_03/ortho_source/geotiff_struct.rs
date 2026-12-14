//! GeoTIFF header and georeferencing data structures.
//!
//! Components defined in this file:
//! - `GeoTiffHeaderSummary`: Summary of a GeoTIFF file header after fast-fail validation.
//! - `GeoTiffGeoreference`: CRS projection and WGS84 bounding box information extracted from GeoTIFF tags.

/// Summary of a GeoTIFF file header after initial validation.
#[derive(Debug, Clone)]
pub struct GeoTiffHeaderSummary {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    pub compression_name: String,
    pub has_alpha: bool,
    pub nodata_value: Option<f64>,
    pub is_min_is_white: bool,
}

/// Georeferencing information extracted from GeoTIFF tags.
#[derive(Debug, Clone)]
pub struct GeoTiffGeoreference {
    pub crs_code: u32,
    pub crs_string: String,
    pub bounds: [[f64; 2]; 2],
}
