//! Perhitungan batas geografis dan Ground Sample Distance.

use serde_json::Value;

use super::models::{AnalysisError, Result};

/// Menghitung [min_lon, min_lat, max_lon, max_lat] dari GeoJSON Polygon
/// (atau MultiPolygon) melalui `aap_geo::geometry_bounds`. Pure function.
pub fn calculate_bounds_from_geometry(geometry: &Value) -> Result<Vec<f64>> {
    aap_geo::geometry_bounds(geometry)
        .map(|bounds| bounds.to_vec())
        .ok_or_else(|| AnalysisError::Value("Invalid polygon coordinates".into()))
}

/// Menghitung Ground Sample Distance (meter/pixel). Pure function.
pub fn calculate_gsd(
    relative_altitude_m: f64,
    focal_length_35mm: f64,
    image_width_px: usize,
    image_height_px: usize,
) -> f64 {
    const SENSOR_DIAGONAL_35MM_MM: f64 = 43.27;
    let diagonal_px = (image_width_px as f64).hypot(image_height_px as f64);
    (relative_altitude_m * SENSOR_DIAGONAL_35MM_MM) / (focal_length_35mm * diagonal_px)
}

/// GSD from altitude and an assumed horizontal field of view. Pure function.
pub fn calculate_gsd_from_hfov(
    relative_altitude_m: f64,
    hfov_deg: f64,
    image_width_px: usize,
) -> f64 {
    let ground_width_m = 2.0 * relative_altitude_m * (hfov_deg / 2.0).to_radians().tan();
    ground_width_m / image_width_px as f64
}

/// Menghitung [min_lon, min_lat, max_lon, max_lat] dari titik GPS pusat + GSD,
/// tanpa AOI, melalui `aap_geo::photo_bounds` (rumus footprint yang sama dengan
/// inti aplikasi). Vektor kosong bila GSD atau dimensi tidak valid. Pure function.
pub fn calculate_bounds_from_gps(
    lat: f64,
    lon: f64,
    gsd_m_per_px: f64,
    image_width_px: usize,
    image_height_px: usize,
) -> Vec<f64> {
    aap_geo::photo_bounds(&aap_geo::FootprintInput {
        lat: Some(lat),
        lon: Some(lon),
        width_px: u32::try_from(image_width_px).ok(),
        height_px: u32::try_from(image_height_px).ok(),
        gsd_m: Some(gsd_m_per_px),
        altitude_m: None,
    })
    .map(|bounds| bounds.to_vec())
    .unwrap_or_default()
}
