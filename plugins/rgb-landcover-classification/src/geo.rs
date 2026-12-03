//! Pure WGS84 georeferencing and AOI polygon/bbox rasterization (Functional Core — zero I/O).

use crate::types::PluginError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const METERS_PER_DEG_LAT: f64 = 111_320.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoReference {
    pub crs: String,
    pub bounds: [f64; 4], // [min_lon, min_lat, max_lon, max_lat]
}

/// Resolve WGS84 georeference using priority:
/// 1. Explicit `image_bounds` parameter override
/// 2. `metadata.georeference` (`crs` in EPSG:4326 / WGS84 + 4-element `bounds`)
/// 3. Fallback from `metadata.gps` (`lat`, `lon`) + `gsd_m_per_px` + image dimensions
pub fn resolve_wgs84_georeference(
    metadata: &Value,
    image_bounds_override: Option<[f64; 4]>,
    gsd_m_per_px: Option<f64>,
    width: usize,
    height: usize,
) -> Option<GeoReference> {
    if let Some(bounds) = image_bounds_override {
        return Some(GeoReference {
            crs: "EPSG:4326".into(),
            bounds,
        });
    }

    if let Some(geo) = metadata.get("georeference").and_then(Value::as_object) {
        let crs = geo.get("crs").and_then(Value::as_str).unwrap_or("");
        if matches!(crs, "EPSG:4326" | "WGS84") {
            if let Some(arr) = geo.get("bounds").and_then(Value::as_array) {
                if arr.len() == 4 {
                    let vals: Option<Vec<f64>> = arr.iter().map(Value::as_f64).collect();
                    if let Some(v) = vals {
                        if v[0] < v[2] && v[1] < v[3] {
                            return Some(GeoReference {
                                crs: "EPSG:4326".into(),
                                bounds: [v[0], v[1], v[2], v[3]],
                            });
                        }
                    }
                }
            }
        }
    }

    let lat = metadata.pointer("/gps/lat").and_then(Value::as_f64)?;
    let lon = metadata.pointer("/gps/lon").and_then(Value::as_f64)?;
    let gsd = gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite())?;
    if width == 0 || height == 0 {
        return None;
    }

    let half_h_deg = (height as f64 * gsd * 0.5) / METERS_PER_DEG_LAT;
    let cos_lat = lat.to_radians().cos().abs().max(0.01);
    let half_w_deg = (width as f64 * gsd * 0.5) / (METERS_PER_DEG_LAT * cos_lat);

    Some(GeoReference {
        crs: "EPSG:4326".into(),
        bounds: [
            (lon - half_w_deg).clamp(-180.0, 180.0),
            (lat - half_h_deg).clamp(-90.0, 90.0),
            (lon + half_w_deg).clamp(-180.0, 180.0),
            (lat + half_h_deg).clamp(-90.0, 90.0),
        ],
    })
}

fn ring_looks_wgs84(ring: &[[f64; 2]], georef: &GeoReference) -> bool {
    let [min_lon, min_lat, max_lon, max_lat] = georef.bounds;
    let margin_x = (max_lon - min_lon).abs().max(0.01) * 0.5;
    let margin_y = (max_lat - min_lat).abs().max(0.01) * 0.5;
    !ring.is_empty()
        && ring.iter().all(|&[x, y]| {
            x >= min_lon - margin_x
                && x <= max_lon + margin_x
                && y >= min_lat - margin_y
                && y <= max_lat + margin_y
        })
}

fn wgs84_ring_to_pixel(
    ring: &[[f64; 2]],
    georef: &GeoReference,
    width: usize,
    height: usize,
) -> Vec<[f64; 2]> {
    let [min_lon, min_lat, max_lon, max_lat] = georef.bounds;
    let span_x = (max_lon - min_lon).max(1e-12);
    let span_y = (max_lat - min_lat).max(1e-12);
    ring.iter()
        .map(|&[lon, lat]| {
            let px = ((lon - min_lon) / span_x) * width as f64;
            let py = ((max_lat - lat) / span_y) * height as f64;
            [px, py]
        })
        .collect()
}

fn point_in_ring(px: f64, py: f64, ring: &[[f64; 2]]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[j][0], ring[j][1]);
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-15) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn rasterize_polygon_rings(
    rings: &[Vec<[f64; 2]>],
    width: usize,
    height: usize,
    georef: Option<&GeoReference>,
) -> Vec<bool> {
    if rings.is_empty() || width == 0 || height == 0 {
        return vec![false; width * height];
    }

    let pixel_rings: Vec<Vec<[f64; 2]>> = rings
        .iter()
        .map(|ring| match georef {
            Some(g) if ring_looks_wgs84(ring, g) => wgs84_ring_to_pixel(ring, g, width, height),
            _ => ring.clone(),
        })
        .collect();

    let outer = &pixel_rings[0];
    let holes = &pixel_rings[1..];

    let (min_x, max_x, min_y, max_y) = outer.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY),
        |(mnx, mxx, mny, mxy), &[x, y]| (mnx.min(x), mxx.max(x), mny.min(y), mxy.max(y)),
    );

    let x0 = (min_x.floor().max(0.0) as usize).min(width);
    let x1 = (max_x.ceil().max(0.0) as usize).min(width);
    let y0 = (min_y.floor().max(0.0) as usize).min(height);
    let y1 = (max_y.ceil().max(0.0) as usize).min(height);

    let mut mask = vec![false; width * height];
    for y in y0..y1 {
        let cy = y as f64 + 0.5;
        for x in x0..x1 {
            let cx = x as f64 + 0.5;
            if point_in_ring(cx, cy, outer) && !holes.iter().any(|h| point_in_ring(cx, cy, h)) {
                mask[y * width + x] = true;
            }
        }
    }
    mask
}

fn parse_ring_coords(val: &Value) -> Option<Vec<[f64; 2]>> {
    val.as_array()?
        .iter()
        .map(|pt| {
            let arr = pt.as_array()?;
            if arr.len() >= 2 {
                Some([arr[0].as_f64()?, arr[1].as_f64()?])
            } else {
                None
            }
        })
        .collect()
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
            [b[0], b[1]],
            [b[2], b[1]],
            [b[2], b[3]],
            [b[0], b[3]],
            [b[0], b[1]],
        ];
        return Ok(rasterize_polygon_rings(&[ring], width, height, georef));
    }

    let geom = if let Some(inner) = aoi_or_geom.get("geometry") {
        inner
    } else {
        aoi_or_geom
    };

    let geom_type = geom.get("type").and_then(Value::as_str).unwrap_or("");
    let coords = geom.get("coordinates").and_then(Value::as_array);

    match (geom_type, coords) {
        ("Polygon", Some(ring_vals)) => {
            let rings: Vec<Vec<[f64; 2]>> = ring_vals
                .iter()
                .filter_map(parse_ring_coords)
                .collect();
            Ok(rasterize_polygon_rings(&rings, width, height, georef))
        }
        ("MultiPolygon", Some(poly_vals)) => {
            let combined = poly_vals.iter().fold(vec![false; width * height], |mut acc, poly| {
                if let Some(ring_vals) = poly.as_array() {
                    let rings: Vec<Vec<[f64; 2]>> =
                        ring_vals.iter().filter_map(parse_ring_coords).collect();
                    let sub = rasterize_polygon_rings(&rings, width, height, georef);
                    for (a, s) in acc.iter_mut().zip(sub) {
                        *a = *a || s;
                    }
                }
                acc
            });
            Ok(combined)
        }
        _ => Err(PluginError::InvalidGeoReference(format!(
            "Unsupported AOI geometry type: '{geom_type}'"
        ))),
    }
}
