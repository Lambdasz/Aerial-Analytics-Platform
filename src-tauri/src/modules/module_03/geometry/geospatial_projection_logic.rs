//! Pure mathematical logic for geospatial coordinate conversion and reprojection to WGS84 (from EPSG:3857 and UTM zones 1–60).
//!
//! Rust built-in note: uses `std::f64::consts::FRAC_PI_2`, extreme constants
//! `f64::{INFINITY, NEG_INFINITY}`, `core::f64` math methods (`to_degrees`,
//! `sin`, `cos`, `tan`, `atan`, `exp`, `sqrt`, `powi`, `powf`, `min`, `max`,
//! `is_nan`, `is_infinite`), and standard library `Iterator::try_fold` (stable since
//! Rust 1.7.0 for angle conversions), rather than custom helpers.
//!
//! Components and functions defined in this file:
//! - `epsg3857_to_wgs84`: Converts Web Mercator meter coordinates to WGS84 decimal degrees (Snyder 1987, p. 44).
//! - `utm_to_wgs84`: Converts UTM coordinates to WGS84 decimal degrees using Snyder (1987) USGS PP-1395 inverse Transverse Mercator series (pp. 57–58, 63–64).
//! - `project_to_wgs84`: Reprojection router from IOGP EPSG codes (`4326`, `3857`, `32601..=32660`, `32701..=32760`) to WGS84.
//! - `compute_wgs84_envelope_from_corners`: Computes a WGS84 bounding box (envelope) from raster corner points.

use std::f64::consts::FRAC_PI_2;

use crate::modules::module_03::error::OrthoImportError;

/// Semi-major axis of the WGS84 reference ellipsoid in meters.
///
/// # Reference
/// - IOGP EPSG Geodetic Parameter Dataset, Ellipsoid `EPSG:7030` (*WGS 84*), derived from
///   DMA Technical Manual 8350.2-B / NGA.STND.0036 (`a = 6,378,137 m`).
pub const WGS84_A: f64 = 6378137.0;

/// Inverse flattening of the WGS84 reference ellipsoid (`1/f`).
///
/// # Reference
/// - IOGP EPSG Geodetic Parameter Dataset, Ellipsoid `EPSG:7030` (*WGS 84*), derived from
///   DMA Technical Manual 8350.2-B / NGA.STND.0036 (`1/f = 298.257223563`).
pub const WGS84_INV_F: f64 = 298.257223563;

/// Standard UTM central-meridian scale factor `k_0` (Snyder 1987, USGS PP-1395, p. 58; EPSG:16150).
const UTM_SCALE_FACTOR_K0: f64 = 0.9996;

/// Standard UTM false easting at the central meridian in meters (Snyder 1987, p. 58; EPSG:16150).
const UTM_FALSE_EASTING_M: f64 = 500_000.0;

/// Standard UTM southern-hemisphere false northing at the equator in meters (Snyder 1987, p. 58; EPSG:16150).
const UTM_SOUTH_FALSE_NORTHING_M: f64 = 10_000_000.0;

/// Converts Web Mercator (`EPSG:3857`) coordinates to WGS84 (`EPSG:4326`) decimal degrees.
///
/// Uses the spherical inverse Mercator equations with `R = WGS84_A` and `lambda_0 = 0`:
/// `lat = 2 * atan(exp(y / a)) - pi/2`, which is algebraically identical to Snyder's
/// `pi/2 - 2 * atan(exp(-y / R))` via `atan(u) + atan(1/u) = pi/2` for `u > 0`.
///
/// # References
/// - Snyder, J. P. (1987). *Map Projections — A Working Manual*, USGS Professional Paper 1395,
///   Ch. 7 (*Mercator Projection — Inverse formulas for the sphere*), Equations (7-4) & (7-5), p. 44.
/// - IOGP EPSG Geodetic Parameter Dataset, `EPSG:3857` (*WGS 84 / Pseudo-Mercator*).
///
/// # Returns
/// `Ok((latitude, longitude))` in decimal degrees.
pub fn epsg3857_to_wgs84(x: f64, y: f64) -> Result<(f64, f64), OrthoImportError> {
    if x.is_nan() || y.is_nan() || x.is_infinite() || y.is_infinite() {
        return Err(OrthoImportError::KoordinatTidakValid(
            "Invalid EPSG:3857 coordinates (NaN or infinite)".to_string(),
        ));
    }

    let lon = (x / WGS84_A).to_degrees();
    // Inverse spherical Mercator formula: lat = (2 * atan(exp(y / a)) - pi / 2)
    let lat = (2.0 * (y / WGS84_A).exp().atan() - FRAC_PI_2).to_degrees();

    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "EPSG:3857 conversion result is out of WGS84 range: lat={}, lon={}",
            lat, lon
        )));
    }

    Ok((lat, lon))
}

/// Pure: Computes WGS84 first and second squared eccentricities `(e^2, e'^2)`
/// (Snyder 1987, USGS PP-1395, Eq. 8-12, p. 64).
fn wgs84_eccentricities() -> (f64, f64) {
    let f = 1.0 / WGS84_INV_F;
    let b = WGS84_A * (1.0 - f);
    let e_sq = (WGS84_A * WGS84_A - b * b) / (WGS84_A * WGS84_A);
    let e_prime_sq = e_sq / (1.0 - e_sq);
    (e_sq, e_prime_sq)
}

/// Pure: Computes the footpoint latitude `phi_1` (radians) on the central meridian from
/// meridional arc distance `M` (Snyder 1987, USGS PP-1395, Eq. 3-24, 7-19, 3-26, p. 63).
fn compute_footpoint_latitude(meridional_arc: f64, e_sq: f64) -> f64 {
    let sqrt_one_minus_e_sq = (1.0 - e_sq).sqrt();
    // Eq. (3-24): e_1 = [1 - (1 - e^2)^(1/2)] / [1 + (1 - e^2)^(1/2)]
    let e1 = (1.0 - sqrt_one_minus_e_sq) / (1.0 + sqrt_one_minus_e_sq);
    // Eq. (7-19): rectifying latitude mu
    let e_sq2 = e_sq * e_sq;
    let e_sq3 = e_sq2 * e_sq;
    let mu =
        meridional_arc / (WGS84_A * (1.0 - e_sq / 4.0 - 3.0 * e_sq2 / 64.0 - 5.0 * e_sq3 / 256.0));
    // Eq. (3-26): series expansion for footpoint latitude phi_1
    mu + (3.0 * e1 / 2.0 - 27.0 * e1.powi(3) / 32.0) * (2.0 * mu).sin()
        + (21.0 * e1.powi(2) / 16.0 - 55.0 * e1.powi(4) / 32.0) * (4.0 * mu).sin()
        + (151.0 * e1.powi(3) / 96.0) * (6.0 * mu).sin()
        + (1097.0 * e1.powi(4) / 512.0) * (8.0 * mu).sin()
}

/// Pure: Computes `(latitude_rad, delta_longitude_rad)` relative to the central meridian
/// from offset easting `x` and footpoint latitude `phi_1`
/// (Snyder 1987, USGS PP-1395, Eq. 8-21–8-25 p. 64; Eq. 8-17–8-18 p. 63).
fn inverse_transverse_mercator_rad(x: f64, phi1: f64, e_sq: f64, e_prime_sq: f64) -> (f64, f64) {
    let (sin_phi1, cos_phi1, tan_phi1) = (phi1.sin(), phi1.cos(), phi1.tan());
    let sin_sq = sin_phi1 * sin_phi1;
    let one_minus_e_sin_sq = 1.0 - e_sq * sin_sq;

    // Eq. (8-21)–(8-25): auxiliary radius and curvature terms at phi_1
    let c1 = e_prime_sq * cos_phi1 * cos_phi1;
    let t1 = tan_phi1 * tan_phi1;
    let n1 = WGS84_A / one_minus_e_sin_sq.sqrt();
    let r1 = WGS84_A * (1.0 - e_sq) / one_minus_e_sin_sq.powf(1.5);
    let d = x / (n1 * UTM_SCALE_FACTOR_K0);

    let d2 = d * d;
    let d3 = d2 * d;
    let d4 = d2 * d2;
    let d5 = d4 * d;
    let d6 = d3 * d3;

    // Eq. (8-17): geodetic latitude phi in radians
    let lat_rad = phi1
        - (n1 * tan_phi1 / r1)
            * (d2 / 2.0
                - (5.0 + 3.0 * t1 + 10.0 * c1 - 4.0 * c1 * c1 - 9.0 * e_prime_sq) * d4 / 24.0
                + (61.0 + 90.0 * t1 + 298.0 * c1 + 45.0 * t1 * t1
                    - 252.0 * e_prime_sq
                    - 3.0 * c1 * c1)
                    * d6
                    / 720.0);

    // Eq. (8-18): longitude offset delta_lambda from central meridian in radians
    let delta_lon_rad = (d - (1.0 + 2.0 * t1 + c1) * d3 / 6.0
        + (5.0 - 2.0 * c1 + 28.0 * t1 - 3.0 * c1 * c1 + 8.0 * e_prime_sq + 24.0 * t1 * t1) * d5
            / 120.0)
        / cos_phi1;

    (lat_rad, delta_lon_rad)
}

/// Converts UTM WGS84 coordinates to WGS84 (`EPSG:4326`) decimal degrees.
///
/// Implements the ellipsoidal inverse Transverse Mercator series expansion from Snyder (1987)
/// over the WGS84 ellipsoid (`EPSG:7030`). Supports the southern hemisphere via the standard
/// `10,000,000 m` False Northing offset.
///
/// # References
/// - Snyder, J. P. (1987). *Map Projections — A Working Manual*, USGS Professional Paper 1395:
///   - UTM grid parameters (`60` zones of `6 deg`, `k_0 = 0.9996`, False Easting `500,000 m`,
///     Southern False Northing `10,000,000 m`): pp. 57–58.
///   - Inverse Transverse Mercator for the ellipsoid: Eq. (3-24), (3-26), (7-19), (8-17), (8-18),
///     (8-20) on p. 63; Eq. (8-12) and (8-21)–(8-25) on p. 64 (citing US Army TM 5-241-8, 1973;
///     Thomas, 1952).
/// - IOGP EPSG Geodetic Parameter Dataset: Ellipsoid `EPSG:7030`, Method `EPSG:9807`,
///   e.g. Conversion `EPSG:16150` (*UTM zone 50S*).
///
/// # Parameters
/// - `easting`: X coordinate in meters (False Easting = `500,000 m`).
/// - `northing`: Y coordinate in meters (False Northing = `10,000,000 m` for southern hemisphere).
/// - `zone`: UTM zone `1..=60`.
/// - `is_south`: `true` if in the southern hemisphere (e.g., UTM 50S in Indonesia).
///
/// # Returns
/// `Ok((latitude, longitude))` in decimal degrees.
pub fn utm_to_wgs84(
    easting: f64,
    northing: f64,
    zone: u8,
    is_south: bool,
) -> Result<(f64, f64), OrthoImportError> {
    if !(1..=60).contains(&zone) {
        return Err(OrthoImportError::CrsTidakDidukung(format!(
            "Invalid UTM zone '{}'. Zone must be between 1 and 60",
            zone
        )));
    }
    if easting.is_nan() || northing.is_nan() || easting.is_infinite() || northing.is_infinite() {
        return Err(OrthoImportError::KoordinatTidakValid(
            "Invalid UTM coordinates (NaN or infinite)".to_string(),
        ));
    }

    let (e_sq, e_prime_sq) = wgs84_eccentricities();
    let x = easting - UTM_FALSE_EASTING_M;
    let y = if is_south {
        northing - UTM_SOUTH_FALSE_NORTHING_M
    } else {
        northing
    };

    // Eq. (8-20): meridional arc M = y / k_0 (since UTM origin latitude phi_0 = 0 => M_0 = 0).
    let phi1 = compute_footpoint_latitude(y / UTM_SCALE_FACTOR_K0, e_sq);
    let (lat_rad, delta_lon_rad) = inverse_transverse_mercator_rad(x, phi1, e_sq, e_prime_sq);

    let lon_origin_deg = ((zone as i32 - 1) * 6 - 180 + 3) as f64;
    let lat = lat_rad.to_degrees();
    let lon = lon_origin_deg + delta_lon_rad.to_degrees();

    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "UTM Zone {}{} conversion result is out of WGS84 range: lat={}, lon={}",
            zone,
            if is_south { 'S' } else { 'N' },
            lat,
            lon
        )));
    }

    Ok((lat, lon))
}

/// Projects a single `(X, Y)` coordinate point from a supported EPSG CRS to WGS84 `(Lat, Lon)`.
///
/// # Reference
/// - IOGP EPSG Geodetic Parameter Dataset (<https://epsg.org>):
///   - `EPSG:4326` — *WGS 84* (Geographic 2D CRS; GeoTIFF/GDAL axis order `x = lon`, `y = lat`).
///   - `EPSG:3857` — *WGS 84 / Pseudo-Mercator* (Spherical Mercator on `WGS84_A`).
///   - `EPSG:32601..=32660` — *WGS 84 / UTM zone 1N–60N* (`zone = code - 32600`).
///   - `EPSG:32701..=32760` — *WGS 84 / UTM zone 1S–60S* (`zone = code - 32700`, e.g. `EPSG:32750`).
pub fn project_to_wgs84(x: f64, y: f64, epsg_code: u32) -> Result<(f64, f64), OrthoImportError> {
    match epsg_code {
        4326 => {
            // Already WGS84: note convention x=lon, y=lat
            if !(-90.0..=90.0).contains(&y) || !(-180.0..=180.0).contains(&x) {
                return Err(OrthoImportError::KoordinatTidakValid(format!(
                    "WGS84 coordinates out of bounds: lat={}, lon={}",
                    y, x
                )));
            }
            Ok((y, x))
        }
        3857 => epsg3857_to_wgs84(x, y),
        // UTM WGS84 North: EPSG 32601 - 32660
        32601..=32660 => {
            let zone = (epsg_code - 32600) as u8;
            utm_to_wgs84(x, y, zone, false)
        }
        // UTM WGS84 South: EPSG 32701 - 32760
        32701..=32760 => {
            let zone = (epsg_code - 32700) as u8;
            utm_to_wgs84(x, y, zone, true)
        }
        other => Err(OrthoImportError::CrsTidakDidukung(format!(
            "EPSG:{}",
            other
        ))),
    }
}

/// Computes a WGS84 bounding box envelope `[[south, west], [north, east]]`
/// from a set of raster corner points.
///
/// Projects each point to WGS84 and takes the extreme values (min/max).
pub fn compute_wgs84_envelope_from_corners(
    corners: &[(f64, f64)],
    epsg_code: u32,
) -> Result<[[f64; 2]; 2], OrthoImportError> {
    if corners.is_empty() {
        return Err(OrthoImportError::KoordinatTidakValid(
            "Image corner list is empty".to_string(),
        ));
    }

    let (min_lat, max_lat, min_lon, max_lon) = corners.iter().try_fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(acc_min_lat, acc_max_lat, acc_min_lon, acc_max_lon), &(x, y)| {
            let (lat, lon) = project_to_wgs84(x, y, epsg_code)?;
            Ok::<_, OrthoImportError>((
                acc_min_lat.min(lat),
                acc_max_lat.max(lat),
                acc_min_lon.min(lon),
                acc_max_lon.max(lon),
            ))
        },
    )?;

    if min_lat >= max_lat || min_lon >= max_lon {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Invalid envelope bounds: south={}, north={}, west={}, east={}",
            min_lat, max_lat, min_lon, max_lon
        )));
    }

    Ok([[min_lat, min_lon], [max_lat, max_lon]])
}
