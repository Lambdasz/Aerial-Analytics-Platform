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

/// Mean Earth radius under WGS84 in meters (`R_1 = (2a + b) / 3 = 6,371,008.7714 m`).
///
/// # Reference
/// - Moritz, H. (2000). *"Geodetic Reference System 1980"*. *Journal of Geodesy*, 74(1), 128–133
///   (IUGG arithmetic mean radius `R_1 = (2a + b) / 3`, applied to WGS84 ellipsoid `a = 6,378,137.0 m`,
///   `b = 6,356,752.3142 m`).
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Computes the great-circle distance between two geographic points using the Haversine formula.
///
/// Uses `c = 2 * atan2(sqrt(a), sqrt(1 - a))`, which is algebraically identical to
/// `2 * arcsin(sqrt(a))` for `a in [0, 1]` and remains numerically stable for both very short
/// and nearly antipodal distances.
///
/// # References
/// - Sinnott, R. W. (1984). *"Virtues of the Haversine"*. *Sky & Telescope*, 68(2), p. 159.
/// - Snyder, J. P. (1987). *Map Projections — A Working Manual*, USGS Professional Paper 1395,
///   Ch. 5, Equation (5-3a), p. 30.
/// - Chamberlain, R. G., & Duquette, W. H. (2007). *"Some Algorithms for Polygons on a Sphere"*,
///   JPL Open Repository (`hdl:2014/41271`), p. 5.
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
