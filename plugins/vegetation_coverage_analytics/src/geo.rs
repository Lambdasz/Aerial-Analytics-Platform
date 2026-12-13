//! Geospatial georeferencing, ground sample distance (GSD), and bounds resolution.
//!
//! Pure coordinates and projection calculations (WGS84).

use serde_json::Value;

/// Helper to extract numeric values from JSON parameters. Pure.
pub fn number_param(parameters: &Value, key: &str) -> Option<f64> {
    match &parameters[key] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// GSD from `parameters["gsd_m"]` first, else Module 1's `metadata["gsd_m"]`. Pure.
pub fn resolve_gsd(parameters: &Value, metadata: &Value) -> Option<f64> {
    number_param(parameters, "gsd_m")
        .filter(|g| *g > 0.0)
        .or_else(|| metadata["gsd_m"].as_f64().filter(|g| *g > 0.0))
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
    fn gsd_priority_is_parameter_then_app_metadata() {
        let metadata = json!({ "gsd_m": 0.02 });
        assert_eq!(resolve_gsd(&json!({}), &metadata), Some(0.02));
        assert_eq!(
            resolve_gsd(&json!({ "gsd_m": 0.05 }), &metadata),
            Some(0.05)
        );
        assert_eq!(resolve_gsd(&json!({}), &json!({})), None);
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
        let expected = aap_geo::photo_bounds(&aap_geo::FootprintInput {
            lat: Some(0.0),
            lon: Some(100.0),
            width_px: Some(4000),
            height_px: Some(3000),
            gsd_m: Some(0.05),
            altitude_m: None,
        });
        assert_eq!(own, expected);
    }
}
