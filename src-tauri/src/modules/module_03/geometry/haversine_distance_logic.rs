//! Pure mathematical logic for geodesic distance calculation using the Haversine formula.
//!
//! Rust built-in note: `f64::to_radians` (as well as `sin`, `cos`, `atan2`, `sqrt`,
//! and `powi` in `calculate_distance`) are Rust standard library methods (`core::f64`,
//! stable since Rust 1.7.0, equivalent to `deg * (PI / 180.0)`), not custom helpers.
//!
//! Components and constants defined in this file:
//! - `EARTH_RADIUS_M`: Mean Earth sphere radius under WGS84 (6,371,008.8 meters).
//! - `calculate_distance`: Computes the great-circle distance between two geographic coordinates (zero I/O).

use crate::modules::module_03::aoi::aoi_entity_struct::Coordinate;

/// Mean Earth radius (meters).
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Computes the great-circle distance between two geographic points (Haversine formula).
///
/// # Arguments
///
/// * `point_a` — `[longitude, latitude]` coordinates of the starting point.
/// * `point_b` — `[longitude, latitude]` coordinates of the ending point.
///
/// # Returns
///
/// Distance in **meters**.
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::geometry::calculate_distance;
///
/// let d = calculate_distance([116.833, -1.270], [116.835, -1.270]);
/// assert!((d - 222.71).abs() < 2.0);
/// ```
pub fn calculate_distance(point_a: Coordinate, point_b: Coordinate) -> f64 {
    let (lon1, lat1) = (point_a[0].to_radians(), point_a[1].to_radians());
    let (lon2, lat2) = (point_b[0].to_radians(), point_b[1].to_radians());
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}
