//! The local equirectangular frame used for photo-sized areas.
//!
//! Over a few hundred metres the Earth is flat enough that one degree of
//! latitude is [`METERS_PER_DEGREE_LAT`] metres and one degree of longitude is
//! that times `cos(lat)`. Every module uses this one frame so footprints,
//! areas and rotations agree.

use crate::Position;

// Referensi: NIMA / NGA TR8350.2 (WGS 84: a = 6,378,137 m => 2*pi*a/360 ≈ 111,319.5 m/deg);
// Snyder (1987), USGS Prof. Paper 1395 (hal. 90-91, Pers. 12-1 & 12-2: Equidistant Cylindrical).
/// Metres in one degree of latitude (and of longitude at the equator).
pub const METERS_PER_DEGREE_LAT: f64 = 111_320.0;

/// Floor for `cos(lat)` so positions near a pole never divide by zero.
const MIN_COS_LAT: f64 = 0.01;

/// `cos(lat)`, kept at or above a small floor near the poles. Pure.
pub fn cos_lat(lat: f64) -> f64 {
    lat.to_radians().cos().abs().max(MIN_COS_LAT)
}

// Referensi: Snyder (1987), USGS Prof. Paper 1395 (hal. 91, Pers. 12-1: x = R*(lon - lon0)*cos(lat));
// NIMA / NGA TR8350.2 (WGS 84).
/// Metres in one degree of longitude at `lat`. Pure.
///
/// ```
/// let at_equator = aap_geo::meters_per_degree_lon(0.0);
/// assert_eq!(at_equator, aap_geo::METERS_PER_DEGREE_LAT);
/// assert!(aap_geo::meters_per_degree_lon(60.0) < at_equator / 1.99);
/// ```
pub fn meters_per_degree_lon(lat: f64) -> f64 {
    METERS_PER_DEGREE_LAT * cos_lat(lat)
}

/// The position `east_m` metres east and `north_m` metres north of `origin`. Pure.
pub fn offset_m_to_lon_lat(origin: Position, east_m: f64, north_m: f64) -> Position {
    (
        origin.0 + east_m / meters_per_degree_lon(origin.1),
        origin.1 + north_m / METERS_PER_DEGREE_LAT,
    )
}

/// `(east_m, north_m)` of `point` relative to `origin`, the inverse of
/// [`offset_m_to_lon_lat`]. Pure.
pub fn lon_lat_to_offset_m(origin: Position, point: Position) -> (f64, f64) {
    (
        (point.0 - origin.0) * meters_per_degree_lon(origin.1),
        (point.1 - origin.1) * METERS_PER_DEGREE_LAT,
    )
}

/// Ground distance in metres between two nearby positions, measured at their
/// mean latitude. Pure.
pub fn local_distance_m(a: Position, b: Position) -> f64 {
    let east = (b.0 - a.0) * meters_per_degree_lon((a.1 + b.1) / 2.0);
    let north = (b.1 - a.1) * METERS_PER_DEGREE_LAT;
    east.hypot(north)
}

/// Turns `point` by `degrees` clockwise about `center` in the local frame,
/// which keeps ground distances and angles. A non-finite angle or a multiple
/// of 360° returns `point` unchanged. Pure.
pub fn rotate_lon_lat(point: Position, center: Position, degrees: f64) -> Position {
    if !degrees.is_finite() || degrees.rem_euclid(360.0) == 0.0 {
        return point;
    }
    let cos = cos_lat(center.1);
    let east = (point.0 - center.0) * cos;
    let north = point.1 - center.1;
    let (sin_t, cos_t) = degrees.to_radians().sin_cos();
    let rotated_east = east * cos_t + north * sin_t;
    let rotated_north = -east * sin_t + north * cos_t;
    (center.0 + rotated_east / cos, center.1 + rotated_north)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Position, b: Position) -> bool {
        (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12
    }

    #[test]
    fn offsets_round_trip() {
        let origin = (116.85, -1.24);
        let point = offset_m_to_lon_lat(origin, 30.0, -40.0);
        let (east, north) = lon_lat_to_offset_m(origin, point);
        assert!((east - 30.0).abs() < 1e-9 && (north + 40.0).abs() < 1e-9);
        assert!((local_distance_m(origin, point) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn a_quarter_turn_moves_north_to_east() {
        let center = (110.0, -7.0);
        let north = (110.0, -6.999);
        let east = rotate_lon_lat(north, center, 90.0);
        assert!((east.1 - center.1).abs() < 1e-12);
        assert!(east.0 > center.0);
        assert!((local_distance_m(center, east) - local_distance_m(center, north)).abs() < 1e-6);
    }

    #[test]
    fn rotation_undoes_itself_and_full_turns_do_nothing() {
        let center = (100.0, 48.0);
        let point = (100.0007, 47.9996);
        let there = rotate_lon_lat(point, center, 217.0);
        assert!(close(rotate_lon_lat(there, center, -217.0), point));
        assert_eq!(rotate_lon_lat(point, center, 360.0), point);
        assert_eq!(rotate_lon_lat(point, center, f64::NAN), point);
    }

    #[test]
    fn cos_lat_never_reaches_zero() {
        assert!(meters_per_degree_lon(90.0) > 0.0);
        assert!(meters_per_degree_lon(-90.0) > 0.0);
    }
}
