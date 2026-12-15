//! The north-up footprint of a nadir photo.
//!
//! The box is centred on the photo's GPS point, `width_px · gsd_m` wide and
//! `height_px · gsd_m` tall when Module 1 stored a GSD. Without one it falls
//! back to an assumed [`ASSUMED_HFOV_DEG`] field of view at the given
//! altitude, with the height from the pixel aspect ratio (or
//! [`DEFAULT_ASPECT`] when the pixel size is unknown).
//!
//! The box is *unrotated*: the real photo is this box turned clockwise by the
//! camera heading about its centre. Plugins map pixels onto this box, which
//! is why the core sends it as `target.metadata.bounds`.

use crate::bounds::{bounds_around, Bounds};

/// Horizontal field of view assumed when no GSD is known, in degrees.
pub const ASSUMED_HFOV_DEG: f64 = 60.0;
/// Height/width ratio assumed when the photo's pixel size is unknown (4:3).
pub const DEFAULT_ASPECT: f64 = 0.75;

/// What a photo footprint is built from. Every field may be missing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FootprintInput {
    /// Latitude of the photo centre, degrees.
    pub lat: Option<f64>,
    /// Longitude of the photo centre, degrees.
    pub lon: Option<f64>,
    /// Image width in pixels.
    pub width_px: Option<u32>,
    /// Image height in pixels.
    pub height_px: Option<u32>,
    /// Ground sample distance in metres per pixel (Module 1's `gsd_m`).
    pub gsd_m: Option<f64>,
    /// Height above ground in metres, used only without a GSD.
    pub altitude_m: Option<f64>,
}

fn positive(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite() && *v > 0.0)
}

// Referensi: Almasi et al. (2024), Drones 8(8), 386 (hal. 6, Pers. 3-4: Dw = GSD * imW, DH = GSD * imH);
// Santos et al. (2023), Int. J. Appl. Earth Obs. Geoinf. 125 (hal. 4, Pers. 1: HFOV & GSD);
// Kainz et al. (2022), Applied Sciences 12(19), 9485 (hal. 8, Pers. 1-3: hubungan hFOV, vFOV, aspect ratio);
// Atik & Arkali (2025), Drones 9(1), 15.
/// `(width_m, height_m)` of the photo on the ground, or `None` when neither a
/// GSD with pixel size nor a positive altitude is known. Pure.
pub fn photo_ground_size_m(input: &FootprintInput) -> Option<(f64, f64)> {
    let pixels = input
        .width_px
        .zip(input.height_px)
        .filter(|(w, h)| *w > 0 && *h > 0)
        .map(|(w, h)| (f64::from(w), f64::from(h)));
    match (positive(input.gsd_m), pixels) {
        (Some(gsd), Some((w, h))) => Some((w * gsd, h * gsd)),
        _ => {
            let altitude = positive(input.altitude_m)?;
            let width_m = 2.0 * altitude * (ASSUMED_HFOV_DEG / 2.0).to_radians().tan();
            let aspect = pixels.map_or(DEFAULT_ASPECT, |(w, h)| h / w);
            Some((width_m, width_m * aspect))
        }
    }
}

/// The photo's north-up `[min_lon, min_lat, max_lon, max_lat]`, or `None`
/// without a finite position or a ground size. Pure.
///
/// ```
/// use aap_geo::{ground_size_m, photo_bounds, FootprintInput};
///
/// let input = FootprintInput {
///     lat: Some(-7.0),
///     lon: Some(110.0),
///     width_px: Some(4000),
///     height_px: Some(3000),
///     gsd_m: Some(0.02),
///     altitude_m: None,
/// };
/// let (w, h) = ground_size_m(photo_bounds(&input).unwrap());
/// assert!((w - 80.0).abs() < 1e-6 && (h - 60.0).abs() < 1e-6);
/// ```
pub fn photo_bounds(input: &FootprintInput) -> Option<Bounds> {
    let lat = input.lat.filter(|v| v.is_finite())?;
    let lon = input.lon.filter(|v| v.is_finite())?;
    let (width_m, height_m) = photo_ground_size_m(input)?;
    Some(bounds_around((lon, lat), width_m, height_m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounds::ground_size_m;
    use crate::projection::METERS_PER_DEGREE_LAT;

    fn input(
        gsd: Option<f64>,
        altitude: Option<f64>,
        pixels: Option<(u32, u32)>,
    ) -> FootprintInput {
        FootprintInput {
            lat: Some(-7.0),
            lon: Some(110.0),
            width_px: pixels.map(|p| p.0),
            height_px: pixels.map(|p| p.1),
            gsd_m: gsd,
            altitude_m: altitude,
        }
    }

    /// The formula every module used before this crate:
    /// `Δlat = h/2 / 111320`, `Δlon = w/2 / (111320 · cos lat)`.
    fn legacy(lat: f64, lon: f64, w_m: f64, h_m: f64) -> Bounds {
        let d_lat = (h_m / 2.0) / METERS_PER_DEGREE_LAT;
        let d_lon = (w_m / 2.0) / (METERS_PER_DEGREE_LAT * lat.to_radians().cos());
        [lon - d_lon, lat - d_lat, lon + d_lon, lat + d_lat]
    }

    fn assert_close(a: Bounds, b: Bounds) {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-9, "{a:?} != {b:?}");
        }
    }

    #[test]
    fn stored_gsd_matches_the_old_per_module_formula() {
        let b = photo_bounds(&input(Some(0.02), Some(100.0), Some((4000, 3000)))).unwrap();
        assert_close(b, legacy(-7.0, 110.0, 80.0, 60.0));
    }

    #[test]
    fn without_gsd_the_assumed_fov_is_used() {
        let b = photo_bounds(&input(None, Some(100.0), Some((4000, 3000)))).unwrap();
        let w = 2.0 * 100.0 * 30f64.to_radians().tan();
        assert_close(b, legacy(-7.0, 110.0, w, w * 0.75));
        let (width_m, _) = ground_size_m(b);
        assert!((width_m - w).abs() < 1e-6);
    }

    #[test]
    fn without_pixels_the_default_aspect_is_used() {
        let b = photo_bounds(&input(Some(0.02), Some(100.0), None)).unwrap();
        let (w, h) = ground_size_m(b);
        assert!((h / w - DEFAULT_ASPECT).abs() < 1e-9);
    }

    #[test]
    fn missing_position_or_size_gives_none() {
        assert!(photo_bounds(&input(None, None, Some((4000, 3000)))).is_none());
        assert!(photo_bounds(&input(None, Some(0.0), Some((4000, 3000)))).is_none());
        let no_lat = FootprintInput {
            lat: None,
            ..input(Some(0.02), None, Some((4000, 3000)))
        };
        assert!(photo_bounds(&no_lat).is_none());
        let nan = FootprintInput {
            lon: Some(f64::NAN),
            ..input(Some(0.02), None, Some((4000, 3000)))
        };
        assert!(photo_bounds(&nan).is_none());
    }

    #[test]
    fn gsd_without_pixels_and_without_altitude_gives_none() {
        assert!(photo_bounds(&input(Some(0.02), None, None)).is_none());
        assert!(photo_bounds(&input(Some(0.02), None, Some((4000, 3000)))).is_some());
    }
}
