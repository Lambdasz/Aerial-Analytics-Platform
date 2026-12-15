//! Parsing GeoJSON polygons, the payload AOI, `image_bounds` and
//! `metadata.bounds` from `serde_json::Value`.

use serde_json::Value;

use crate::bounds::{bounds_of_positions, bounds_valid, Bounds};
use crate::{Polygon, Position, Ring};

fn finite(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| v.is_finite())
}

fn parse_position(value: &Value) -> Option<Position> {
    let pair = value.as_array()?;
    Some((finite(pair.first()?)?, finite(pair.get(1)?)?))
}

/// A ring from a GeoJSON coordinate array: at least 3 positions, every one a
/// finite `[lon, lat, ...]`. Pure.
pub fn parse_ring(value: &Value) -> Option<Ring> {
    let ring: Ring = value
        .as_array()?
        .iter()
        .map(parse_position)
        .collect::<Option<_>>()?;
    (ring.len() >= 3).then_some(ring)
}

fn parse_polygon(value: &Value) -> Option<Polygon> {
    let polygon: Polygon = value
        .as_array()?
        .iter()
        .map(parse_ring)
        .collect::<Option<_>>()?;
    (!polygon.is_empty()).then_some(polygon)
}

/// The geometry of a GeoJSON `Feature` (or an AOI wrapper with a
/// `geometry` field), or the value itself when it is a geometry.
fn geometry_of(value: &Value) -> &Value {
    match (value.get("geometry"), value.get("coordinates")) {
        (Some(geometry), None) => geometry,
        _ => value,
    }
}

/// Polygons of a GeoJSON `Polygon`, `MultiPolygon` or a `Feature` holding
/// one. `None` for other types or malformed coordinates. Pure.
///
/// ```
/// use serde_json::json;
///
/// let g = json!({ "type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 0]]] });
/// assert_eq!(aap_geo::geometry_polygons(&g).unwrap().len(), 1);
/// ```
pub fn geometry_polygons(value: &Value) -> Option<Vec<Polygon>> {
    let geometry = geometry_of(value);
    let coordinates = geometry.get("coordinates")?;
    match geometry.get("type").and_then(Value::as_str) {
        Some("Polygon") => Some(vec![parse_polygon(coordinates)?]),
        Some("MultiPolygon") => {
            let polygons: Vec<Polygon> = coordinates
                .as_array()?
                .iter()
                .map(parse_polygon)
                .collect::<Option<_>>()?;
            (!polygons.is_empty()).then_some(polygons)
        }
        // Untyped geometries were accepted as a Polygon before the AOI
        // contract named its type.
        None => Some(vec![parse_polygon(coordinates)?]),
        Some(_) => None,
    }
}

/// Bounds of a geometry: its polygons, or a legacy `coordinates` array of
/// four numbers `[min_lon, min_lat, max_lon, max_lat]`. Pure.
pub fn geometry_bounds(value: &Value) -> Option<Bounds> {
    if let Some(polygons) = geometry_polygons(value) {
        return bounds_of_positions(polygons.into_iter().flatten().flatten());
    }
    let numbers: Vec<f64> = geometry_of(value)
        .get("coordinates")?
        .as_array()?
        .iter()
        .map(finite)
        .collect::<Option<_>>()?;
    (numbers.len() == 4).then(|| [numbers[0], numbers[1], numbers[2], numbers[3]])
}

/// Polygons of the payload's `aoi.geometry`. Pure.
pub fn aoi_polygons(payload: &Value) -> Option<Vec<Polygon>> {
    geometry_polygons(payload.get("aoi")?.get("geometry")?)
}

// Referensi: Butler et al. (2016), IETF RFC 7946: The GeoJSON Format (§3.1.6 Polygon linear rings).
/// Exterior ring of the payload AOI's first polygon. Pure.
///
/// ```
/// use serde_json::json;
///
/// let p = json!({ "aoi": { "geometry": { "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]] } } });
/// assert_eq!(aap_geo::aoi_ring(&p).map(|r| r.len()), Some(3));
/// ```
pub fn aoi_ring(payload: &Value) -> Option<Ring> {
    aoi_polygons(payload)?
        .into_iter()
        .next()?
        .into_iter()
        .next()
}

/// Bounds of the payload AOI (polygons or a 4-number bbox). Pure.
pub fn aoi_bounds(payload: &Value) -> Option<Bounds> {
    geometry_bounds(payload.get("aoi")?.get("geometry")?)
}

// Referensi: Butler et al. (2016), IETF RFC 7946: The GeoJSON Format (§5 Bounding Box [west, south, east, north]).
/// Valid bounds from an array of four numbers or a JSON string holding one
/// (form fields arrive as text). Anything else, or `min >= max`, is `None`.
/// Pure.
///
/// ```
/// use serde_json::json;
///
/// assert_eq!(
///     aap_geo::parse_bounds_value(&json!("[115.0, 29.0, 116.0, 30.0]")),
///     Some([115.0, 29.0, 116.0, 30.0])
/// );
/// assert_eq!(aap_geo::parse_bounds_value(&json!([2.0, 0.0, 1.0, 1.0])), None);
/// ```
pub fn parse_bounds_value(value: &Value) -> Option<Bounds> {
    let decoded;
    let items = match value {
        Value::Array(items) => items,
        Value::String(text) if !text.trim().is_empty() => {
            decoded = serde_json::from_str::<Value>(text).ok()?;
            decoded.as_array()?
        }
        _ => return None,
    };
    let numbers: Vec<f64> = items.iter().map(finite).collect::<Option<_>>()?;
    let bounds = <[f64; 4]>::try_from(numbers).ok()?;
    bounds_valid(bounds).then_some(bounds)
}

/// Strict `image_bounds` text: a JSON array or `min_lon,min_lat,max_lon,max_lat`
/// within WGS84 ranges. Blank text is `Ok(None)`. Pure.
pub fn parse_bounds_text(text: &str) -> Result<Option<Bounds>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let values: Vec<f64> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid image_bounds: {e}"))?
    } else {
        trimmed
            .split(',')
            .map(|part| {
                part.trim()
                    .parse::<f64>()
                    .map_err(|e| format!("invalid image_bounds number: {e}"))
            })
            .collect::<Result<_, _>>()?
    };
    let [min_lon, min_lat, max_lon, max_lat] = <[f64; 4]>::try_from(values).map_err(|_| {
        "image_bounds must contain 4 numbers: min_lon,min_lat,max_lon,max_lat".to_string()
    })?;
    let lon = -180.0..=180.0;
    let lat = -90.0..=90.0;
    if !lon.contains(&min_lon)
        || !lon.contains(&max_lon)
        || !lat.contains(&min_lat)
        || !lat.contains(&max_lat)
        || min_lon >= max_lon
        || min_lat >= max_lat
    {
        return Err(
            "image_bounds must satisfy -180<=min_lon<max_lon<=180 and -90<=min_lat<max_lat<=90"
                .into(),
        );
    }
    Ok(Some([min_lon, min_lat, max_lon, max_lat]))
}

/// The core's precomputed photo footprint, `target.metadata.bounds`. Pure.
pub fn metadata_bounds(metadata: &Value) -> Option<Bounds> {
    parse_bounds_value(metadata.get("bounds")?)
}

/// The photo centre `(lon, lat)` from `target.metadata.gps`. Pure.
pub fn metadata_gps(metadata: &Value) -> Option<Position> {
    let gps = metadata.get("gps")?;
    Some((finite(gps.get("lon")?)?, finite(gps.get("lat")?)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn polygon_multipolygon_and_feature_parse() {
        let ring = json!([[0, 0], [2, 0], [2, 2], [0, 0]]);
        let polygon = json!({ "type": "Polygon", "coordinates": [ring] });
        let multi = json!({ "type": "MultiPolygon", "coordinates": [[ring], [ring]] });
        let feature = json!({ "type": "Feature", "geometry": polygon, "properties": {} });
        assert_eq!(geometry_polygons(&polygon).unwrap().len(), 1);
        assert_eq!(geometry_polygons(&multi).unwrap().len(), 2);
        assert_eq!(geometry_polygons(&feature).unwrap().len(), 1);
        assert!(geometry_polygons(&json!({ "type": "Point", "coordinates": [0, 0] })).is_none());
    }

    #[test]
    fn malformed_rings_are_rejected() {
        let short = json!({ "type": "Polygon", "coordinates": [[[0, 0], [1, 1]]] });
        let text = json!({ "type": "Polygon", "coordinates": [[[0, 0], ["a", 1], [1, 1]]] });
        assert!(geometry_polygons(&short).is_none());
        assert!(geometry_polygons(&text).is_none());
    }

    #[test]
    fn aoi_bounds_reads_polygons_and_legacy_bbox() {
        let polygon = json!({ "aoi": { "geometry": {
            "type": "Polygon", "coordinates": [[[1.0, 2.0], [3.0, 0.5], [2.0, 4.0]]] } } });
        assert_eq!(aoi_bounds(&polygon), Some([1.0, 0.5, 3.0, 4.0]));
        let bbox = json!({ "aoi": { "geometry": { "coordinates": [1.0, 2.0, 3.0, 4.0] } } });
        assert_eq!(aoi_bounds(&bbox), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(aoi_bounds(&json!({})), None);
    }

    #[test]
    fn bounds_text_is_strict() {
        assert_eq!(parse_bounds_text("  "), Ok(None));
        assert_eq!(
            parse_bounds_text("110,-7,110.1,-6.9"),
            Ok(Some([110.0, -7.0, 110.1, -6.9]))
        );
        assert!(parse_bounds_text("[1,2,3]").is_err());
        assert!(parse_bounds_text("200,0,201,1").is_err());
        assert!(parse_bounds_text("1,0,0,1").is_err());
    }

    #[test]
    fn metadata_fields_parse() {
        let metadata = json!({ "gps": { "lat": -7.0, "lon": 110.0 }, "bounds": [1, 2, 3, 4] });
        assert_eq!(metadata_gps(&metadata), Some((110.0, -7.0)));
        assert_eq!(metadata_bounds(&metadata), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(metadata_bounds(&json!({ "bounds": [3, 2, 1, 4] })), None);
    }
}
