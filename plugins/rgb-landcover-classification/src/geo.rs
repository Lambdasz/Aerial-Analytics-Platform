//! Pure WGS84 georeferencing and AOI polygon/bbox rasterization (Functional Core — zero I/O).

use crate::types::PluginError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoReference {
    pub crs: String,
    pub bounds: [f64; 4], // [min_lon, min_lat, max_lon, max_lat]
}

/// Resolve WGS84 georeference using priority:
/// 1. Explicit `image_bounds` parameter override
/// 2. `metadata.georeference` (`crs` in EPSG:4326 / WGS84 + 4-element `bounds`)
/// 3. The app's `metadata.bounds` (Module 1's footprint), unless an explicit
///    `gsd_m_per_px` changed the scale it was built from
/// 4. Fallback from `metadata.gps` (`lat`, `lon`) + `gsd_m_per_px` + image dimensions,
///    via the shared `aap_geo::photo_bounds`
pub fn resolve_wgs84_georeference(
    metadata: &Value,
    image_bounds_override: Option<[f64; 4]>,
    gsd_m_per_px: Option<f64>,
    gsd_overridden: bool,
    width: usize,
    height: usize,
) -> Option<GeoReference> {
    let wgs84 = |bounds: [f64; 4]| GeoReference {
        crs: "EPSG:4326".into(),
        bounds,
    };
    if let Some(bounds) = image_bounds_override {
        return Some(wgs84(bounds));
    }

    let meta_wgs84_bounds = metadata
        .get("georeference")
        .and_then(Value::as_object)
        .filter(|geo| {
            matches!(
                geo.get("crs").and_then(Value::as_str).unwrap_or(""),
                "EPSG:4326" | "WGS84"
            )
        })
        .and_then(|geo| geo.get("bounds"))
        .and_then(aap_geo::parse_bounds_value);
    if let Some(bounds) = meta_wgs84_bounds {
        return Some(wgs84(bounds));
    }

    let sources = aap_geo::BoundsSources {
        payload: &Value::Null,
        parameters: &Value::Null,
        metadata,
        gsd_m: gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite()),
        gsd_overridden,
        width_px: width,
        height_px: height,
    };
    aap_geo::resolve::footprint_from_metadata(&sources).map(wgs84)
}

fn ring_looks_wgs84(ring: &[(f64, f64)], georef: &GeoReference) -> bool {
    let [min_lon, min_lat, max_lon, max_lat] = georef.bounds;
    let margin_x = (max_lon - min_lon).abs().max(0.01) * 0.5;
    let margin_y = (max_lat - min_lat).abs().max(0.01) * 0.5;
    !ring.is_empty()
        && ring.iter().all(|&(x, y)| {
            x >= min_lon - margin_x
                && x <= max_lon + margin_x
                && y >= min_lat - margin_y
                && y <= max_lat + margin_y
        })
}

/// Rings arrive either in WGS84 (mapped onto the image through `georef`) or
/// already in pixel coordinates; the mask itself is `aap_geo`'s.
fn rasterize_polygon_rings(
    rings: &[aap_geo::Ring],
    width: usize,
    height: usize,
    georef: Option<&GeoReference>,
) -> Vec<bool> {
    let pixel_rings: Vec<aap_geo::Ring> = rings
        .iter()
        .map(|ring| match georef {
            Some(g) if ring_looks_wgs84(ring, g) => ring
                .iter()
                .map(|&at| aap_geo::lon_lat_to_pixel(g.bounds, width, height, at))
                .collect(),
            _ => ring.clone(),
        })
        .collect();
    aap_geo::pixel_polygon_mask(width, height, &pixel_rings)
}

/// Pure rasterization of GeoJSON `Polygon`, `MultiPolygon`, `geojson_bbox`, or AOI wrapper object.
pub fn rasterize_geometry_mask(
    aoi_or_geom: &Value,
    width: usize,
    height: usize,
    georef: Option<&GeoReference>,
) -> Result<Vec<bool>, PluginError> {
    if aoi_or_geom.is_null() {
        return Ok(vec![true; width * height]);
    }

    let kind = aoi_or_geom
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("");

    if kind == "geojson_bbox" {
        let bbox = aoi_or_geom
            .get("bbox")
            .and_then(Value::as_array)
            .ok_or_else(|| PluginError::InvalidGeoReference("geojson_bbox missing bbox".into()))?;
        if bbox.len() != 4 {
            return Err(PluginError::InvalidGeoReference(
                "geojson_bbox requires 4 coordinates".into(),
            ));
        }
        let b: Vec<f64> = bbox
            .iter()
            .map(|v| {
                v.as_f64()
                    .ok_or_else(|| PluginError::InvalidGeoReference("non-numeric bbox".into()))
            })
            .collect::<Result<_, _>>()?;
        let ring = vec![
            (b[0], b[1]),
            (b[2], b[1]),
            (b[2], b[3]),
            (b[0], b[3]),
            (b[0], b[1]),
        ];
        return Ok(rasterize_polygon_rings(&[ring], width, height, georef));
    }

    let geom = aoi_or_geom.get("geometry").unwrap_or(aoi_or_geom);
    let geom_type = geom.get("type").and_then(Value::as_str).unwrap_or("");
    if !matches!(geom_type, "Polygon" | "MultiPolygon") {
        return Err(PluginError::InvalidGeoReference(format!(
            "Unsupported AOI geometry type: '{geom_type}'"
        )));
    }
    let polygons = aap_geo::geometry_polygons(geom).ok_or_else(|| {
        PluginError::InvalidGeoReference(
            "AOI rings need at least 3 numeric [x, y] positions".into(),
        )
    })?;
    let sub_masks: Vec<Vec<bool>> = polygons
        .iter()
        .map(|polygon| rasterize_polygon_rings(polygon, width, height, georef))
        .collect();
    Ok((0..width * height)
        .map(|idx| sub_masks.iter().any(|sub| sub[idx]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn app_footprint_is_used_unless_the_gsd_is_explicit() {
        let meta = json!({
            "gps": { "lat": 0.0, "lon": 100.0 },
            "gsd_m": 0.02,
            "bounds": [99.9, -0.1, 100.1, 0.1]
        });
        let app = resolve_wgs84_georeference(&meta, None, Some(0.02), false, 4000, 3000).unwrap();
        assert_eq!(app.bounds, [99.9, -0.1, 100.1, 0.1]);
        let own = resolve_wgs84_georeference(&meta, None, Some(0.05), true, 4000, 3000).unwrap();
        let (width_m, _) = aap_geo::ground_size_m(own.bounds);
        assert!((width_m - 200.0).abs() < 1e-6);
        let forced =
            resolve_wgs84_georeference(&meta, Some([1.0, 2.0, 3.0, 4.0]), None, false, 4, 4);
        assert_eq!(forced.unwrap().bounds, [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn holes_and_multipolygons_rasterize() {
        let georef = GeoReference {
            crs: "EPSG:4326".into(),
            bounds: [0.0, 0.0, 10.0, 10.0],
        };
        let square = |x: f64, y: f64, s: f64| {
            json!([[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]])
        };
        let holed = json!({ "type": "Polygon", "coordinates": [square(0.0, 0.0, 10.0), square(4.0, 4.0, 2.0)] });
        let mask = rasterize_geometry_mask(&holed, 10, 10, Some(&georef)).unwrap();
        assert_eq!(mask.iter().filter(|&&b| b).count(), 96);
        let multi = json!({ "type": "MultiPolygon",
            "coordinates": [[square(0.0, 0.0, 1.0)], [square(9.0, 9.0, 1.0)]] });
        let mask = rasterize_geometry_mask(&multi, 10, 10, Some(&georef)).unwrap();
        assert_eq!(mask.iter().filter(|&&b| b).count(), 2);
        let point = json!({ "type": "Point", "coordinates": [1.0, 1.0] });
        assert!(rasterize_geometry_mask(&point, 10, 10, Some(&georef)).is_err());
    }
}
