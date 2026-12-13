//! Berkas ini berisi logika validasi murni untuk koordinat geografis dan geometri GeoJSON.
//!
//! Catatan fungsi bawaan Rust: memanfaatkan `f64::is_finite` (`core::f64`) untuk menolak nilai
//! `NaN`/`Infinity`, range check bawaan `core::ops::RangeInclusive::contains`, serta `enumerate`
//! dan `iter` untuk memvalidasi setiap ring poligon.
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `validate_coordinate`: Memastikan nilai lintang dan bujur finite dan dalam rentang sah WGS84.
//! - `validate_fixed_ring`: Memastikan cincin poligon koordinat tetap tertutup dan minimal 4 titik.
//! - `validate_dynamic_ring`: Memastikan cincin poligon dinamis tertutup dan valid.
//! - `validate_polygon`: Memvalidasi seluruh cincin batas luar dan lubang poligon.
//! - `SpatialGeometry::validate`: Memeriksa validitas Point, LineString, dan Polygon GeoJSON.

use crate::modules::module_03::aoi::aoi_entity_struct::Polygon;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Memvalidasi satu koordinat geografis WGS84.
///
/// # Arguments
///
/// * `longitude` — bujur, rentang valid `-180.0..=180.0`.
/// * `latitude` — lintang, rentang valid `-90.0..=90.0`.
///
/// # Errors
///
/// Mengembalikan [`MapControllerError::InvalidGeometry`] jika koordinat tidak hingga
/// atau berada di luar batas yang diizinkan.
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::geometry::validate_coordinate;
///
/// assert!(validate_coordinate(116.833, -1.270).is_ok());
/// assert!(validate_coordinate(250.0, -1.270).is_err());
/// ```
pub fn validate_coordinate(longitude: f64, latitude: f64) -> Result<(), MapControllerError> {
    if !longitude.is_finite() || !latitude.is_finite() {
        return Err(MapControllerError::InvalidGeometry(
            "Coordinates contain NaN or infinity".to_string(),
        ));
    }
    if !(-180.0..=180.0).contains(&longitude) {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Longitude {longitude} is out of range -180..=180"
        )));
    }
    if !(-90.0..=90.0).contains(&latitude) {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Latitude {latitude} is out of range -90..=90"
        )));
    }
    Ok(())
}

/// Memvalidasi satu pasangan koordinat WGS84 pada konteks geometri tertentu.
fn validate_point_coords(lon: f64, lat: f64, context: &str) -> Result<(), MapControllerError> {
    validate_coordinate(lon, lat)
        .map_err(|err| MapControllerError::InvalidGeometry(format!("{context}: {err}")))
}

/// Memvalidasi ring poligon koordinat tetap `&[[f64; 2]]`.
fn validate_fixed_ring(ring_idx: usize, ring: &[[f64; 2]]) -> Result<(), MapControllerError> {
    if ring.len() < 4 {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Ring {ring_idx} requires at least 4 points (including closing vertex)"
        )));
    }
    if ring.first() != ring.last() {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Ring {ring_idx} is not closed"
        )));
    }
    ring.iter()
        .enumerate()
        .try_for_each(|(point_idx, &[lon, lat])| {
            validate_point_coords(lon, lat, &format!("Ring {ring_idx}, point {point_idx}"))
        })
}

/// Memvalidasi ring poligon koordinat dinamis `&[Vec<f64>]`.
fn validate_dynamic_ring(ring_idx: usize, ring: &[Vec<f64>]) -> Result<(), MapControllerError> {
    if ring.len() < 4 {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Ring {ring_idx} requires at least 4 points (including closing vertex)"
        )));
    }
    let first = ring.first().unwrap();
    let last = ring.last().unwrap();
    if first != last {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Ring {ring_idx} is not closed"
        )));
    }
    ring.iter().enumerate().try_for_each(|(point_idx, point)| {
        if point.len() != 2 {
            return Err(MapControllerError::InvalidGeometry(format!(
                "Point {point_idx} in ring {ring_idx} requires exactly 2 coordinates [lon, lat]"
            )));
        }
        validate_point_coords(
            point[0],
            point[1],
            &format!("Ring {ring_idx}, point {point_idx}"),
        )
    })
}

/// Memvalidasi geometri poligon AOI (ring tertutup, minimal 4 titik, koordinat valid).
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::geometry::validate_polygon;
///
/// let valid = vec![vec![
///     [116.833, -1.270],
///     [116.834, -1.270],
///     [116.834, -1.271],
///     [116.833, -1.271],
///     [116.833, -1.270],
/// ]];
/// assert!(validate_polygon(&valid).is_ok());
/// ```
pub fn validate_polygon(polygon: &Polygon) -> Result<(), MapControllerError> {
    if polygon.is_empty() {
        return Err(MapControllerError::InvalidGeometry(
            "Polygon has no rings".to_string(),
        ));
    }
    polygon
        .iter()
        .enumerate()
        .try_for_each(|(ring_idx, ring)| validate_fixed_ring(ring_idx, ring))
}

impl SpatialGeometry {
    /// Memvalidasi integritas koordinat geometri spasial GeoJSON secara deterministik.
    pub fn validate(&self) -> Result<(), MapControllerError> {
        match self {
            SpatialGeometry::Point { coordinates } => {
                if coordinates.len() != 2 {
                    return Err(MapControllerError::InvalidGeometry(format!(
                        "Point geometry requires exactly 2 coordinates [lon, lat], got {}",
                        coordinates.len()
                    )));
                }
                validate_point_coords(coordinates[0], coordinates[1], "Point geometry")?;
            }
            SpatialGeometry::Polygon { coordinates } => {
                if coordinates.is_empty() {
                    return Err(MapControllerError::InvalidGeometry(
                        "Polygon has no rings".to_string(),
                    ));
                }
                coordinates
                    .iter()
                    .enumerate()
                    .try_for_each(|(ring_idx, ring)| validate_dynamic_ring(ring_idx, ring))?;
            }
            SpatialGeometry::LineString { coordinates } => {
                if coordinates.len() < 2 {
                    return Err(MapControllerError::InvalidGeometry(format!(
                        "LineString geometry requires at least 2 points, got {}",
                        coordinates.len()
                    )));
                }
                coordinates
                    .iter()
                    .enumerate()
                    .try_for_each(|(point_idx, point)| {
                        if point.len() != 2 {
                            return Err(MapControllerError::InvalidGeometry(format!(
                                "Point {point_idx} in LineString requires exactly 2 coordinates [lon, lat]"
                            )));
                        }
                        validate_point_coords(
                            point[0],
                            point[1],
                            &format!("LineString point {point_idx}"),
                        )
                    })?;
            }
        }
        Ok(())
    }
}
