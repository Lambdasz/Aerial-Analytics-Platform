//! Perhitungan batas geografis dan Ground Sample Distance.

use serde_json::Value;

use super::models::{AnalysisError, Result};

/// Menghitung [min_lon, min_lat, max_lon, max_lat] dari GeoJSON Polygon. Pure function.
pub fn calculate_bounds_from_geometry(geometry: &Value) -> Result<Vec<f64>> {
    let ring = geometry["coordinates"][0]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or_else(|| AnalysisError::Value("Invalid polygon coordinates".into()))?;

    let coords = ring
        .iter()
        .map(|pt| {
            pt[0]
                .as_f64()
                .zip(pt[1].as_f64())
                .ok_or_else(|| AnalysisError::Value("Invalid polygon coordinate point".into()))
        })
        .collect::<Result<Vec<(f64, f64)>>>()?;

    let min = |f: fn(&(f64, f64)) -> f64| coords.iter().map(f).fold(f64::INFINITY, f64::min);
    let max = |f: fn(&(f64, f64)) -> f64| coords.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    Ok(vec![min(|p| p.0), min(|p| p.1), max(|p| p.0), max(|p| p.1)])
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

/// Menghitung [min_lon, min_lat, max_lon, max_lat] dari titik GPS pusat + GSD, tanpa AOI. Pure function.
pub fn calculate_bounds_from_gps(
    lat: f64,
    lon: f64,
    gsd_m_per_px: f64,
    image_width_px: usize,
    image_height_px: usize,
) -> Vec<f64> {
    const METERS_PER_DEGREE_LAT: f64 = 111_320.0;
    let ground_width_m = image_width_px as f64 * gsd_m_per_px;
    let ground_height_m = image_height_px as f64 * gsd_m_per_px;

    let delta_lat = (ground_height_m / 2.0) / METERS_PER_DEGREE_LAT;
    let delta_lon = (ground_width_m / 2.0) / (METERS_PER_DEGREE_LAT * lat.to_radians().cos());

    vec![
        lon - delta_lon,
        lat - delta_lat,
        lon + delta_lon,
        lat + delta_lat,
    ]
}
