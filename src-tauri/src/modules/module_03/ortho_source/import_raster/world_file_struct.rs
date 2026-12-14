//! Struct definitions for ESRI World File & `.prj` parsing parameters and results.

/// 6-line affine parameter structure from a standard ESRI World File.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldFileParameters {
    /// Line 1 (A): Pixel size along the X axis (e.g., Easting or Longitude per pixel)
    pub a: f64,
    /// Line 2 (D): Y-axis rotation term
    pub d: f64,
    /// Line 3 (B): X-axis rotation term
    pub b: f64,
    /// Line 4 (E): Pixel size along the Y axis (usually negative)
    pub e: f64,
    /// Line 5 (C): X coordinate of the center of the upper-left pixel
    pub c: f64,
    /// Line 6 (F): Y coordinate of the center of the upper-left pixel
    pub f: f64,
}

/// Complete World File parsing result with WGS84 bounds and detected CRS.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldFileResult {
    /// WGS84 bounding box: [[south, west], [north, east]]
    pub bounds: [[f64; 2]; 2],
    /// Detected EPSG code (e.g., 4326, 32750, 3857)
    pub detected_crs: u32,
}
