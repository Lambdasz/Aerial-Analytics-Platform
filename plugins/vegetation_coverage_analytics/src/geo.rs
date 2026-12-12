//! Geospatial georeferencing, ground sample distance (GSD), and bounds resolution.
//!
//! Pure coordinates and projection calculations (WGS84).

use serde_json::Value;

use crate::types::ASSUMED_HFOV_DEG;

/// Ground sample distance from altitude and 35 mm-equivalent focal length. Pure.
pub fn calculate_gsd(
    relative_altitude_m: f64,
    focal_length_35mm: f64,
    image_width_px: usize,
    image_height_px: usize,
) -> Option<f64> {
    const SENSOR_DIAGONAL_35MM_MM: f64 = 43.27;
    if relative_altitude_m <= 0.0 || focal_length_35mm <= 0.0 {
        return None;
    }
    let diagonal_px = (image_width_px as f64).hypot(image_height_px as f64);
    if diagonal_px <= 0.0 {
        return None;
    }
    Some((relative_altitude_m * SENSOR_DIAGONAL_35MM_MM) / (focal_length_35mm * diagonal_px))
}

/// Ground sample distance from altitude and an assumed horizontal field of view. Pure.
pub fn calculate_gsd_from_hfov(
    relative_altitude_m: f64,
    hfov_deg: f64,
    image_width_px: usize,
) -> Option<f64> {
    if relative_altitude_m <= 0.0 || image_width_px == 0 || !(1.0..179.0).contains(&hfov_deg) {
        return None;
    }
    let ground_width_m = 2.0 * relative_altitude_m * (hfov_deg / 2.0).to_radians().tan();
    Some(ground_width_m / image_width_px as f64)
}

/// Footprint `[min_lon, min_lat, max_lon, max_lat]` from the GPS centre and
/// GSD, via the shared `aap_geo::photo_bounds`. Pure.
pub fn bounds_from_gps(
    lat: f64,
    lon: f64,
    gsd_m: f64,
    image_width_px: usize,
    image_height_px: usize,
) -> Option<[f64; 4]> {
    aap_geo::photo_bounds(&aap_geo::FootprintInput {
        lat: Some(lat),
        lon: Some(lon),
        width_px: u32::try_from(image_width_px).ok(),
        height_px: u32::try_from(image_height_px).ok(),
        gsd_m: Some(gsd_m).filter(|g| *g > 0.0),
        altitude_m: None,
    })
}

pub use aap_geo::pixel_centers;

/// Outer ring of the payload AOI as lon/lat pairs (`aap_geo::aoi_ring`). Pure.
pub fn aoi_ring(payload: &Value) -> Option<Vec<(f64, f64)>> {
    aap_geo::aoi_ring(payload)
}

/// Bounds of the payload AOI: polygon or bbox array (`aap_geo::aoi_bounds`). Pure.
pub fn bounds_from_aoi(payload: &Value) -> Option<[f64; 4]> {
    aap_geo::aoi_bounds(payload)
}

pub fn metadata_number(metadata: &Value, key: &str) -> Option<f64> {
    metadata[key].as_f64()
}

/// Helper to extract numeric values from JSON parameters. Pure.
pub fn number_param(parameters: &Value, key: &str) -> Option<f64> {
    match &parameters[key] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// GSD from parameters first, then metadata (focal length, then assumed HFOV). Pure.
pub fn resolve_gsd(
    parameters: &Value,
    metadata: &Value,
    width: usize,
    height: usize,
) -> Option<f64> {
    if let Some(gsd) = number_param(parameters, "gsd_m").filter(|g| *g > 0.0) {
        return Some(gsd);
    }
    // Module 1 computes one GSD per image at import; prefer it so every
    // module measures area at the same scale.
    if let Some(gsd) = metadata_number(metadata, "gsd_m").filter(|g| *g > 0.0) {
        return Some(gsd);
    }
    let altitude = metadata_number(metadata, "relative_altitude")
        .or_else(|| metadata_number(metadata, "altitude"));
    let altitude = altitude.filter(|a| *a > 0.0)?;
    if let Some(focal) = metadata_number(metadata, "focal_length_35mm") {
        if focal > 0.0 {
            return calculate_gsd(altitude, focal, width, height);
        }
    }
    calculate_gsd_from_hfov(altitude, ASSUMED_HFOV_DEG, width)
}

/// Explicit `[min_lon, min_lat, max_lon, max_lat]` override supplied by the
/// caller (the app sends the visible flight-photo tile so the grid lines up
/// with the imagery instead of the full camera footprint). Pure.
pub fn parse_bounds_override(parameters: &Value) -> Option<[f64; 4]> {
    aap_geo::parse_bounds_value(&parameters["image_bounds"])
}

/// Bounds in the order shared by every plugin
/// (`aap_geo::resolve_photo_bounds`): `image_bounds` override, AOI, the app's
/// `metadata.bounds` (unless a `gsd_m` parameter changed the scale), then
/// GPS + GSD. Pure.
pub fn resolve_bounds(
    payload: &Value,
    parameters: &Value,
    metadata: &Value,
    gsd_m: Option<f64>,
    width: usize,
    height: usize,
) -> Option<[f64; 4]> {
    aap_geo::resolve_photo_bounds(&aap_geo::BoundsSources {
        payload,
        parameters,
        metadata,
        gsd_m,
        gsd_overridden: number_param(parameters, "gsd_m").is_some_and(|g| g > 0.0),
        width_px: width,
        height_px: height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gsd_fallbacks_behave() {
        assert!(calculate_gsd(0.0, 24.0, 4000, 3000).is_none());
        let gsd = calculate_gsd(100.0, 24.0, 4000, 3000).unwrap();
        assert!(gsd > 0.0);
        let hfov = calculate_gsd_from_hfov(100.0, 60.0, 4000).unwrap();
        assert!((hfov - (2.0 * 100.0 * 30.0_f64.to_radians().tan() / 4000.0)).abs() < 1e-12);
        assert!(calculate_gsd_from_hfov(-1.0, 60.0, 4000).is_none());
    }

    #[test]
    fn gsd_priority_is_parameter_then_app_metadata_then_estimate() {
        let metadata =
            json!({ "gsd_m": 0.02, "relative_altitude": 100.0, "focal_length_35mm": 24.0 });
        assert_eq!(resolve_gsd(&json!({}), &metadata, 4000, 3000), Some(0.02));
        assert_eq!(
            resolve_gsd(&json!({ "gsd_m": 0.05 }), &metadata, 4000, 3000),
            Some(0.05)
        );
        let estimated = resolve_gsd(
            &json!({}),
            &json!({ "relative_altitude": 100.0 }),
            4000,
            3000,
        );
        assert!(estimated.is_some_and(|g| g != 0.02));
    }

    #[test]
    fn bounds_center_on_gps_point() {
        let bounds = bounds_from_gps(0.0, 0.0, 1.0, 100, 50).unwrap();
        assert!((bounds[0] + bounds[2]).abs() < 1e-9);
        assert!((bounds[1] + bounds[3]).abs() < 1e-9);
        assert!(bounds_from_gps(0.0, 0.0, 0.0, 10, 10).is_none());
    }

    #[test]
    fn resolve_bounds_prefers_aoi_over_gps() {
        let payload = json!({
            "aoi": {
                "type": "geojson_polygon",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[[10.0, 10.0], [10.0, 11.0], [11.0, 11.0], [11.0, 10.0], [10.0, 10.0]]]
                }
            }
        });
        let parameters = json!({});
        let metadata = json!({
            "gps": { "lat": 0.0, "lon": 0.0 }
        });
        let bounds = resolve_bounds(&payload, &parameters, &metadata, Some(1.0), 100, 50).unwrap();
        // AOI bounds take precedence over GPS footprint; GPS is used when AOI is absent.
        assert_eq!(bounds, [10.0, 10.0, 11.0, 11.0]);
        let gps_only =
            resolve_bounds(&json!({}), &parameters, &metadata, Some(1.0), 100, 50).unwrap();
        assert!(gps_only[0] < 0.0 && gps_only[2] > 0.0);
        assert!(gps_only[1] < 0.0 && gps_only[3] > 0.0);
    }

    #[test]
    fn app_footprint_is_used_unless_the_gsd_is_overridden() {
        let metadata = json!({
            "gps": { "lat": 0.0, "lon": 100.0 },
            "gsd_m": 0.02,
            "bounds": [99.9, -0.1, 100.1, 0.1]
        });
        let payload = json!({});
        let app = resolve_bounds(&payload, &json!({}), &metadata, Some(0.02), 4000, 3000);
        assert_eq!(app, Some([99.9, -0.1, 100.1, 0.1]));
        let overridden = json!({ "gsd_m": 0.05 });
        let own = resolve_bounds(&payload, &overridden, &metadata, Some(0.05), 4000, 3000);
        assert_eq!(own, bounds_from_gps(0.0, 100.0, 0.05, 4000, 3000));
    }
}
