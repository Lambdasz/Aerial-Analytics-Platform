//! Berkas ini berisi logika matematika murni perhitungan luas poligon bola dan keliling.
//!
//! Catatan fungsi bawaan Rust: pemanggilan `f64::to_radians`, `sin`, dan `abs` di berkas ini
//! merupakan method bawaan pustaka standar Rust (`core::f64`, stabil sejak Rust 1.7.0, ekuivalen
//! `deg * (PI / 180.0)`), disertai iterator fungsional `core::slice::windows`, `enumerate`,
//! `fold`, dan `sum`, bukan fungsi buatan sendiri.
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `calculate_area`: Menghitung luas permukaan poligon WGS84 berbasis metode Spherical Excess (zero I/O).
//! - `calculate_perimeter`: Menghitung keliling total batas luar poligon menggunakan Haversine (zero I/O).

use super::haversine_distance_logic::{calculate_distance, EARTH_RADIUS_M};
use crate::modules::module_03::aoi::aoi_entity_struct::Polygon;

/// Menghitung luas poligon bola (spherical excess).
///
/// Ring pertama = outer (ditambah), ring berikutnya = hole (dikurangi).
///
/// # Returns
///
/// Luas dalam satuan **meter persegi**.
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

/// Menghitung keliling poligon (total panjang batas).
///
/// # Returns
///
/// Keliling dalam satuan **meter**.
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
