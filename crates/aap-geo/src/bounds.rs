//! `[min_lon, min_lat, max_lon, max_lat]` boxes.

use crate::projection::{meters_per_degree_lon, METERS_PER_DEGREE_LAT};
use crate::Position;

/// `[min_lon, min_lat, max_lon, max_lat]` in WGS84 degrees, the order of
/// `image_bounds` and `metadata.bounds`.
pub type Bounds = [f64; 4];

/// Whether `bounds` is four finite numbers with `min < max` on both axes. Pure.
///
/// ```
/// assert!(aap_geo::bounds_valid([110.0, -7.0, 110.1, -6.9]));
/// assert!(!aap_geo::bounds_valid([110.1, -7.0, 110.0, -6.9]));
/// assert!(!aap_geo::bounds_valid([f64::NAN, -7.0, 110.0, -6.9]));
/// ```
pub fn bounds_valid(bounds: Bounds) -> bool {
    bounds.iter().all(|v| v.is_finite()) && bounds[2] > bounds[0] && bounds[3] > bounds[1]
}

/// Smallest box holding every position, or `None` for no positions or a
/// non-finite value. The box may be flat (a single point or a line). Pure.
pub fn bounds_of_positions<I>(positions: I) -> Option<Bounds>
where
    I: IntoIterator<Item = Position>,
{
    let init = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let bounds = positions.into_iter().fold(init, |acc, (lon, lat)| {
        [
            acc[0].min(lon),
            acc[1].min(lat),
            acc[2].max(lon),
            acc[3].max(lat),
        ]
    });
    bounds.iter().all(|v| v.is_finite()).then_some(bounds)
}

// Referensi: Snyder (1987), USGS Prof. Paper 1395 (proyeksi Equirectangular lokal);
// Santos et al. (2023), Int. J. Appl. Earth Obs. Geoinf. 125 (hal. 4, Pers. 2-3: batas simetris dari pusat).
/// The north-up box of `width_m` × `height_m` metres centred on `center`. Pure.
pub fn bounds_around(center: Position, width_m: f64, height_m: f64) -> Bounds {
    let half_lon = (width_m / 2.0) / meters_per_degree_lon(center.1);
    let half_lat = (height_m / 2.0) / METERS_PER_DEGREE_LAT;
    [
        center.0 - half_lon,
        center.1 - half_lat,
        center.0 + half_lon,
        center.1 + half_lat,
    ]
}

/// `(width_m, height_m)` of a box on the ground, measured at its centre
/// latitude. Pure.
///
/// ```
/// let (w, h) = aap_geo::ground_size_m([0.0, 0.0, 0.001, 0.002]);
/// assert!((w - 111.32).abs() < 1e-3 && (h - 222.64).abs() < 1e-3);
/// ```
pub fn ground_size_m(bounds: Bounds) -> (f64, f64) {
    let center_lat = (bounds[1] + bounds[3]) / 2.0;
    (
        (bounds[2] - bounds[0]) * meters_per_degree_lon(center_lat),
        (bounds[3] - bounds[1]) * METERS_PER_DEGREE_LAT,
    )
}

/// Centre `(lon, lat)` of a box. Pure.
pub fn bounds_center(bounds: Bounds) -> Position {
    ((bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_of_positions_folds_and_rejects_empty() {
        let b = bounds_of_positions([(1.0, 2.0), (3.0, 0.5), (2.0, 4.0)]).unwrap();
        assert_eq!(b, [1.0, 0.5, 3.0, 4.0]);
        assert!(bounds_of_positions(Vec::<Position>::new()).is_none());
    }

    #[test]
    fn bounds_around_has_the_requested_ground_size() {
        let b = bounds_around((110.0, -7.0), 80.0, 60.0);
        let (w, h) = ground_size_m(b);
        assert!((w - 80.0).abs() < 1e-6 && (h - 60.0).abs() < 1e-6);
        assert_eq!(bounds_center(b), (110.0, -7.0));
    }
}
