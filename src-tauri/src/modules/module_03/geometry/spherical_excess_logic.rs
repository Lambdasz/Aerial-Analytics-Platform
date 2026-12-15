//! Pure mathematical logic for spherical polygon area and perimeter calculation.
//!
//! Rust built-in note: `f64::to_radians`, `sin`, and `abs` in this file are Rust standard
//! library methods (`core::f64`, stable since Rust 1.7.0, equivalent to `deg * (PI / 180.0)`),
//! paired with functional iterators `core::slice::windows`, `enumerate`, `fold`, and `sum`,
//! rather than custom helpers.
//!
//! Components and functions defined in this file:
//! - `calculate_area`: Computes WGS84 polygon surface area using the Spherical Excess method (zero I/O).
//! - `calculate_perimeter`: Computes total polygon boundary perimeter using Haversine (zero I/O).

use super::haversine_distance_logic::{calculate_distance, EARTH_RADIUS_M};
use crate::modules::module_03::aoi::aoi_entity_struct::Polygon;

/// Computes the surface area of a geographic polygon on a sphere using the
/// Chamberlain & Duquette (2007) trapezoidal spherical integration approximation.
///
/// For each edge `(lon1, lat1) -> (lon2, lat2)` in radians, accumulates the signed polar
/// spherical trapezoid contribution `A_{i,i+1} = (R^2 / 2) * (lon2 - lon1) * (2 + sin(lat1) + sin(lat2))`.
/// First ring = outer boundary (added), subsequent rings = holes (subtracted).
/// For aerial-survey scale polygons (short edges relative to Earth's radius), this matches
/// exact spherical excess (`E * R^2`) while avoiding ill-conditioned l'Huilier tangent products.
///
/// # References
/// - Chamberlain, R. G., & Duquette, W. H. (2007). *"Some Algorithms for Polygons on a Sphere"*,
///   Jet Propulsion Laboratory / California Institute of Technology (AAG Annual Meeting, April 2007;
///   JPL Open Repository `hdl:2014/41271`), Section *Area of a Polygon on a Sphere — The Spherical
///   Case: Approximation*, p. 7.
/// - Moritz, H. (2000). *"Geodetic Reference System 1980"*, *Journal of Geodesy*, 74(1), 128–133
///   (mean sphere radius [`EARTH_RADIUS_M`]).
///
/// # Returns
///
/// Area in **square meters**.
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::geometry::calculate_area;
///
/// let aoi = vec![vec![
///     [116.833, -1.270],
///     [116.834, -1.270],
///     [116.834, -1.271],
///     [116.833, -1.271],
///     [116.833, -1.270],
/// ]];
/// assert!(calculate_area(&aoi) > 0.0);
/// ```
pub fn calculate_area(polygon: &Polygon) -> f64 {
    if polygon.is_empty() || polygon[0].len() < 4 {
        return 0.0;
    }
    let total: f64 = polygon.iter().enumerate().fold(0.0, |acc, (idx, ring)| {
        let sign = if idx == 0 { 1.0 } else { -1.0 };
        let ring_area: f64 = ring
            .windows(2)
            .map(|pair| {
                let lon1 = pair[0][0].to_radians();
                let lat1 = pair[0][1].to_radians();
                let lon2 = pair[1][0].to_radians();
                let lat2 = pair[1][1].to_radians();
                (lon2 - lon1) * (2.0 + lat1.sin() + lat2.sin())
            })
            .sum();
        acc + sign * (ring_area * EARTH_RADIUS_M * EARTH_RADIUS_M / 2.0).abs()
    });
    total.abs()
}

/// Computes the polygon perimeter (total boundary length).
///
/// # Returns
///
/// Perimeter in **meters**.
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::geometry::calculate_perimeter;
///
/// let aoi = vec![vec![
///     [116.833, -1.270],
///     [116.834, -1.270],
///     [116.834, -1.271],
///     [116.833, -1.271],
///     [116.833, -1.270],
/// ]];
/// assert!(calculate_perimeter(&aoi) > 0.0);
/// ```
pub fn calculate_perimeter(polygon: &Polygon) -> f64 {
    polygon
        .iter()
        .map(|ring| {
            if ring.len() < 2 {
                return 0.0;
            }
            ring.windows(2)
                .map(|w| calculate_distance(w[0], w[1]))
                .sum::<f64>()
        })
        .sum()
}
