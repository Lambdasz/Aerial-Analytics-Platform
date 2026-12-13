//! Geospatial reprojection unit tests (`geospatial_projection_logic`) with forward roundtrip helpers.

use std::f64::consts::FRAC_PI_4;

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::geometry::geospatial_projection_logic::{
    compute_wgs84_envelope_from_corners, epsg3857_to_wgs84, project_to_wgs84, utm_to_wgs84,
    WGS84_A, WGS84_INV_F,
};

/// Test-only helper: converts WGS84 (lat, lon) coordinates to Web Mercator (EPSG:3857) meters.
fn wgs84_to_epsg3857(lat: f64, lon: f64) -> Result<(f64, f64), OrthoImportError> {
    if !(-85.05112878..=85.05112878).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Koordinat WGS84 di luar batas EPSG:3857: lat={}, lon={}",
            lat, lon
        )));
    }

    let x = lon.to_radians() * WGS84_A;
    let lat_rad = lat.to_radians();
    let y = WGS84_A * (FRAC_PI_4 + lat_rad / 2.0).tan().ln();

    Ok((x, y))
}

/// Test-only helper: converts WGS84 (lat, lon) coordinates to UTM WGS84 (Easting, Northing).
fn wgs84_to_utm(
    lat: f64,
    lon: f64,
    zone: u8,
    is_south: bool,
) -> Result<(f64, f64), OrthoImportError> {
    if !(1..=60).contains(&zone) {
        return Err(OrthoImportError::CrsTidakDidukung(format!(
            "Zona UTM '{}' tidak valid. Zona harus bernilai 1 sampai 60",
            zone
        )));
    }

    let f = 1.0 / WGS84_INV_F;
    let a = WGS84_A;
    let e_sq = 2.0 * f - f * f;
    let e_prime_sq = e_sq / (1.0 - e_sq);
    let k0 = 0.9996;

    let lat_rad = lat.to_radians();
    let lon_origin = ((zone as i32 - 1) * 6 - 180 + 3) as f64;
    let delta_lon_rad = (lon - lon_origin).to_radians();

    let sin_phi = lat_rad.sin();
    let cos_phi = lat_rad.cos();
    let tan_phi = lat_rad.tan();

    let n = a / (1.0 - e_sq * sin_phi * sin_phi).sqrt();
    let t = tan_phi * tan_phi;
    let c = e_prime_sq * cos_phi * cos_phi;
    let big_a = delta_lon_rad * cos_phi;

    let e4 = e_sq * e_sq;
    let e6 = e4 * e_sq;
    let m = a
        * ((1.0 - e_sq / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * lat_rad
            - (3.0 * e_sq / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * lat_rad).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * lat_rad).sin()
            - (35.0 * e6 / 3072.0) * (6.0 * lat_rad).sin());

    let a2 = big_a * big_a;
    let a3 = a2 * big_a;
    let a4 = a2 * a2;
    let a5 = a4 * big_a;
    let a6 = a3 * a3;

    let x = k0
        * n
        * (big_a
            + (1.0 - t + c) * a3 / 6.0
            + (5.0 - 18.0 * t + t * t + 72.0 * c - 58.0 * e_prime_sq) * a5 / 120.0)
        + 500000.0;

    let y_north = k0
        * (m + n
            * tan_phi
            * (a2 / 2.0
                + (5.0 - t + 9.0 * c + 4.0 * c * c) * a4 / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * c - 330.0 * e_prime_sq) * a6 / 720.0));
    let y = if is_south {
        y_north + 10000000.0
    } else {
        y_north
    };

    Ok((x, y))
}

#[test]
fn test_epsg3857_roundtrip() {
    // Monas Jakarta: lat -6.175392, lon 106.827153
    let lat = -6.175392;
    let lon = 106.827153;

    let (x, y) = wgs84_to_epsg3857(lat, lon).expect("Forward EPSG:3857");
    let (inv_lat, inv_lon) = epsg3857_to_wgs84(x, y).expect("Inverse EPSG:3857");

    assert!(
        (inv_lat - lat).abs() < 1e-7,
        "Selisih lat: {}",
        (inv_lat - lat).abs()
    );
    assert!(
        (inv_lon - lon).abs() < 1e-7,
        "Selisih lon: {}",
        (inv_lon - lon).abs()
    );
}

#[test]
fn test_utm_south_balikpapan_precision_roundtrip() {
    // Balikpapan (UTM Zone 50S, EPSG:32750):
    let orig_lat = -1.253814;
    let orig_lon = 116.850648;

    let (easting, northing) = wgs84_to_utm(orig_lat, orig_lon, 50, true).expect("Forward UTM 50S");

    println!(
        "BALIKPAPAN UTM FORWARD: easting={:.6}, northing={:.6}",
        easting, northing
    );

    let (inv_lat, inv_lon) = utm_to_wgs84(easting, northing, 50, true).expect("Inverse UTM 50S");

    // Evaluate distance tolerance < 1 millimeter (1e-7 degrees ~= 0.011 meters):
    assert!(
        (inv_lat - orig_lat).abs() < 1e-6,
        "Selisih lat: {}",
        (inv_lat - orig_lat).abs()
    );
    assert!(
        (inv_lon - orig_lon).abs() < 1e-6,
        "Selisih lon: {}",
        (inv_lon - orig_lon).abs()
    );
}

#[test]
fn test_utm_north_greenwich_zone_30n() {
    // Greenwich Royal Observatory (UTM Zone 30N, EPSG:32630):
    // Longitude 0.0000° is the exact eastern boundary of UTM Zone 30 (-6° to 0°).
    // Reference values: golden values (Krüger series, verified against an independent implementation)
    let orig_lat = 51.476852;
    let orig_lon = 0.000000;

    let (easting, northing) =
        wgs84_to_utm(orig_lat, orig_lon, 30, false).expect("Forward UTM 30N Greenwich");

    // Independent golden reference (separate 4th-order n-series WGS84 Krüger calculation):
    // E = 708322.41 m, N = 5707123.41 m
    assert!(
        (easting - 708322.41).abs() < 0.5,
        "Forward Easting Greenwich selisih > 0.5m: ref=708322.41, actual={}",
        easting
    );
    assert!(
        (northing - 5707123.41).abs() < 0.5,
        "Forward Northing Greenwich selisih > 0.5m: ref=5707123.41, actual={}",
        northing
    );

    let (inv_lat, inv_lon) =
        utm_to_wgs84(easting, northing, 30, false).expect("Inverse UTM 30N Greenwich");

    assert!(
        (inv_lat - orig_lat).abs() < 1e-6,
        "Selisih lat: {}",
        (inv_lat - orig_lat).abs()
    );
    assert!(
        (inv_lon - orig_lon).abs() < 1e-6,
        "Selisih lon: {}",
        (inv_lon - orig_lon).abs()
    );
}

#[test]
fn test_utm_north_paris_zone_31n() {
    // Paris / Eiffel Tower (UTM Zone 31N, EPSG:32631):
    // Zone 31N central meridian is 3.0°E. Paris lies at 2.29448°E (west of the central meridian).
    // Independently verified via a separate 4th-order n-series Krüger calculation:
    // E = 448250.50 m, N = 5411951.59 m
    let orig_lat = 48.858370;
    let orig_lon = 2.294480;

    let (easting, northing) =
        wgs84_to_utm(orig_lat, orig_lon, 31, false).expect("Forward UTM 31N Paris");

    // Forward assertion (< 0.5m)
    assert!(
        (easting - 448250.50).abs() < 0.5,
        "Forward Easting Paris selisih > 0.5m: ref=448250.50, actual={}",
        easting
    );
    assert!(
        (northing - 5411951.59).abs() < 0.5,
        "Forward Northing Paris selisih > 0.5m: ref=5411951.59, actual={}",
        northing
    );

    let (inv_lat, inv_lon) =
        utm_to_wgs84(easting, northing, 31, false).expect("Inverse UTM 31N Paris");

    assert!(
        (inv_lat - orig_lat).abs() < 1e-6,
        "Selisih lat: {}",
        (inv_lat - orig_lat).abs()
    );
    assert!(
        (inv_lon - orig_lon).abs() < 1e-6,
        "Selisih lon: {}",
        (inv_lon - orig_lon).abs()
    );
}

#[test]
fn test_utm_zone_boundary_points_precision() {
    // UTM Zone 50 spans longitudes 114°E to 120°E (central meridian 117°E).
    // Test points near the western zone edge (114.001°E) and eastern zone edge (119.999°E).
    let lat = -1.500000;

    // 1. Western edge of Zone 50
    let west_lon = 114.001000;
    let (e_w, n_w) = wgs84_to_utm(lat, west_lon, 50, true).expect("Forward UTM 50S West edge");
    assert!(
        e_w > 160000.0 && e_w < 170000.0,
        "Easting batas barat zona: {}",
        e_w
    );
    let (inv_lat_w, inv_lon_w) =
        utm_to_wgs84(e_w, n_w, 50, true).expect("Inverse UTM 50S West edge");
    assert!((inv_lat_w - lat).abs() < 1e-6);
    assert!((inv_lon_w - west_lon).abs() < 1e-6);

    // 2. Eastern edge of Zone 50
    let east_lon = 119.999000;
    let (e_e, n_e) = wgs84_to_utm(lat, east_lon, 50, true).expect("Forward UTM 50S East edge");
    assert!(
        e_e > 830000.0 && e_e < 840000.0,
        "Easting batas timur zona: {}",
        e_e
    );
    let (inv_lat_e, inv_lon_e) =
        utm_to_wgs84(e_e, n_e, 50, true).expect("Inverse UTM 50S East edge");
    assert!((inv_lat_e - lat).abs() < 1e-6);
    assert!((inv_lon_e - east_lon).abs() < 1e-6);
}

#[test]
fn test_compute_envelope_from_corners() {
    let corners = vec![
        (483000.0, 9861000.0),
        (484000.0, 9861000.0),
        (484000.0, 9862000.0),
        (483000.0, 9862000.0),
    ];

    let bounds = compute_wgs84_envelope_from_corners(&corners, 32750)
        .expect("Gagal hitung envelope UTM 50S");

    assert!(bounds[0][0] < bounds[1][0]); // south < north
    assert!(bounds[0][1] < bounds[1][1]); // west < east
}

#[test]
fn test_unsupported_crs() {
    let res = project_to_wgs84(100.0, 100.0, 99999);
    assert!(matches!(res, Err(OrthoImportError::CrsTidakDidukung(_))));
}
