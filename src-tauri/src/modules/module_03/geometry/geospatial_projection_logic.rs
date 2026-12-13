//! Pure mathematical logic for geospatial coordinate conversion and reprojection to WGS84 (from EPSG:3857 and UTM zones 1–60).
//!
//! Rust built-in note: uses `std::f64::consts::FRAC_PI_2`, extreme constants
//! `f64::{INFINITY, NEG_INFINITY}`, `core::f64` math methods (`to_degrees`,
//! `sin`, `cos`, `tan`, `atan`, `exp`, `sqrt`, `powi`, `powf`, `min`, `max`,
//! `is_nan`, `is_infinite`), and standard library `Iterator::try_fold` (stable since
//! Rust 1.7.0 for angle conversions), rather than custom helpers.
//!
//! Components and functions defined in this file:
//! - `epsg3857_to_wgs84`: Converts Web Mercator meter coordinates to WGS84 decimal degrees.
//! - `utm_to_wgs84`: Converts UTM coordinates to WGS84 decimal degrees using Snyder/Karney series.
//! - `project_to_wgs84`: Reprojection router from supported EPSG codes to WGS84.
//! - `compute_wgs84_envelope_from_corners`: Computes a WGS84 bounding box (envelope) from raster corner points.

use std::f64::consts::FRAC_PI_2;

use crate::modules::module_03::error::OrthoImportError;

/// Semi-major axis of the WGS84 ellipsoid (meters).
pub const WGS84_A: f64 = 6378137.0;

/// Inverse flattening of the WGS84 ellipsoid (1/f).
pub const WGS84_INV_F: f64 = 298.257223563;

/// Converts Web Mercator (EPSG:3857) coordinates to WGS84 (EPSG:4326) decimal degrees.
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

/// Converts UTM WGS84 coordinates to WGS84 (EPSG:4326) decimal degrees.
///
/// Uses the Snyder/Karney inverse formulation based on the WGS84 ellipsoid.
/// Supports the southern hemisphere with a 10,000,000 m False Northing offset.
///
/// # Parameters
/// - `easting`: X coordinate in meters (False Easting = 500,000 m).
/// - `northing`: Y coordinate in meters (False Northing = 10,000,000 m for the southern hemisphere).
/// - `zone`: UTM zone 1–60.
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

    let f = 1.0 / WGS84_INV_F;
    let a = WGS84_A;
    let b = a * (1.0 - f);
    let e_sq = (a * a - b * b) / (a * a); // e^2
    let e_prime_sq = e_sq / (1.0 - e_sq); // e'^2
    let k0 = 0.9996;

    let x = easting - 500000.0;
    let y = if is_south {
        northing - 10000000.0
    } else {
        northing
    };

    let m = y / k0;
    let e1 = (1.0 - (1.0 - e_sq).sqrt()) / (1.0 + (1.0 - e_sq).sqrt());

    let mu =
        m / (a * (1.0 - e_sq / 4.0 - 3.0 * e_sq * e_sq / 64.0 - 5.0 * e_sq * e_sq * e_sq / 256.0));

    let phi1 = mu
        + (3.0 * e1 / 2.0 - 27.0 * e1.powi(3) / 32.0) * (2.0 * mu).sin()
        + (21.0 * e1.powi(2) / 16.0 - 55.0 * e1.powi(4) / 32.0) * (4.0 * mu).sin()
        + (151.0 * e1.powi(3) / 96.0) * (6.0 * mu).sin()
        + (1097.0 * e1.powi(4) / 512.0) * (8.0 * mu).sin();

    let sin_phi1 = phi1.sin();
    let cos_phi1 = phi1.cos();
    let tan_phi1 = phi1.tan();

    let c1 = e_prime_sq * cos_phi1 * cos_phi1;
    let t1 = tan_phi1 * tan_phi1;
    let n1 = a / (1.0 - e_sq * sin_phi1 * sin_phi1).sqrt();
    let r1 = a * (1.0 - e_sq) / (1.0 - e_sq * sin_phi1 * sin_phi1).powf(1.5);
    let d = x / (n1 * k0);

    let d2 = d * d;
    let d3 = d2 * d;
    let d4 = d2 * d2;
    let d5 = d4 * d;
    let d6 = d3 * d3;

    let lat_rad = phi1
        - (n1 * tan_phi1 / r1)
            * (d2 / 2.0
                - (5.0 + 3.0 * t1 + 10.0 * c1 - 4.0 * c1 * c1 - 9.0 * e_prime_sq) * d4 / 24.0
                + (61.0 + 90.0 * t1 + 298.0 * c1 + 45.0 * t1 * t1
                    - 252.0 * e_prime_sq
                    - 3.0 * c1 * c1)
                    * d6
                    / 720.0);

    let lon_origin = ((zone as i32 - 1) * 6 - 180 + 3) as f64; // Central meridian
    let lon_rad = (d - (1.0 + 2.0 * t1 + c1) * d3 / 6.0
        + (5.0 - 2.0 * c1 + 28.0 * t1 - 3.0 * c1 * c1 + 8.0 * e_prime_sq + 24.0 * t1 * t1) * d5
            / 120.0)
        / cos_phi1;

    let lat = lat_rad.to_degrees();
    let lon = lon_origin + lon_rad.to_degrees();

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

/// Projects a single `(X, Y)` coordinate point from a given CRS to WGS84 `(Lat, Lon)`.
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
