//! GeoJSON polygons in WGS84: parsing, point-in-polygon and area.
//! Feature 5 (Area-Based Tree Counting) and the area used by Feature 6.
//!
//! REFERENCE: Liu et al. (2022), Accuracy Assessment of a UAV Direct Georeferencing
//! Method and Impact of the Configuration of Ground Control Points, Drones 6(2):30,
//! <https://doi.org/10.3390/drones6020030> (`docs/references/liu_2022_uav_direct_georeferencing_gsd.pdf`)
//! REFERENCE: Gan, Wang & Iio (2023), Tree Crown Detection and Delineation in a Temperate
//! Deciduous Forest from UAV RGB Imagery Using Deep Learning Approaches, Remote Sensing
//! 15(3):778, <https://doi.org/10.3390/rs15030778> (`docs/references/gan_2023_uav_rgb_deepforest_tree_crown.pdf`)

use serde::Serialize;
use serde_json::Value;

use crate::error::{PluginError, Result};
use crate::model::GeoCoordinate;

const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// `(longitude, latitude)`, GeoJSON order.
pub type Position = (f64, f64);
pub type Ring = Vec<Position>;
/// First ring is the exterior, the rest are holes.
pub type Polygon = Vec<Ring>;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AreaCount {
    pub plot_id: String,
    pub tree_count: usize,
    pub outside_count: usize,
}

fn invalid(message: impl Into<String>) -> PluginError {
    PluginError::InvalidGeometry(message.into())
}

fn parse_position(raw: &Value) -> Result<Position> {
    let pair = raw
        .as_array()
        .filter(|p| p.len() >= 2)
        .ok_or_else(|| invalid(format!("Invalid position in ring: {raw}")))?;
    match (pair[0].as_f64(), pair[1].as_f64()) {
        (Some(lon), Some(lat)) => Ok((lon, lat)),
        _ => Err(invalid(format!("Invalid position in ring: {raw}"))),
    }
}

fn parse_ring(raw: &Value) -> Result<Ring> {
    let positions = raw
        .as_array()
        .filter(|r| r.len() >= 4)
        .ok_or_else(|| invalid("A polygon ring needs at least 4 positions"))?;
    let ring = positions
        .iter()
        .map(parse_position)
        .collect::<Result<Ring>>()?;
    if ring.first() != ring.last() {
        return Err(invalid(
            "A polygon ring must be closed (first == last position)",
        ));
    }
    Ok(ring)
}

fn parse_polygon(raw: &Value) -> Result<Polygon> {
    raw.as_array()
        .filter(|rings| !rings.is_empty())
        .ok_or_else(|| invalid("Polygon coordinates must be a non-empty list of rings"))?
        .iter()
        .map(parse_ring)
        .collect()
}

/// Geometry of a GeoJSON Feature, or the value itself when it is already a geometry.
pub fn geometry_of(boundary: &Value) -> &Value {
    match boundary.get("geometry") {
        Some(geometry) if boundary.get("type").and_then(Value::as_str) == Some("Feature") => {
            geometry
        }
        _ => boundary,
    }
}

/// Accept a GeoJSON Feature, Polygon or MultiPolygon.
pub fn parse_polygons(boundary: &Value) -> Result<Vec<Polygon>> {
    let geometry = geometry_of(boundary);
    let coordinates = geometry.get("coordinates").unwrap_or(&Value::Null);
    match geometry.get("type").and_then(Value::as_str) {
        Some("Polygon") => Ok(vec![parse_polygon(coordinates)?]),
        Some("MultiPolygon") => coordinates
            .as_array()
            .filter(|polygons| !polygons.is_empty())
            .ok_or_else(|| invalid("MultiPolygon coordinates must be a non-empty list"))?
            .iter()
            .map(parse_polygon)
            .collect(),
        other => Err(invalid(format!(
            "Expected Polygon or MultiPolygon, got '{}'",
            other.unwrap_or("none")
        ))),
    }
}

/// Plot id of a Feature: `properties.plot_id`, then `id`, then `properties.name`.
pub fn plot_id_of(boundary: &Value, default: &str) -> String {
    let property = |key: &str| boundary.get("properties").and_then(|p| p.get(key));
    [property("plot_id"), boundary.get("id"), property("name")]
        .into_iter()
        .flatten()
        .find(|value| !value.is_null())
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_else(|| default.to_string())
}

/// Ray casting: count the edges a ray going east from `point` crosses.
fn point_in_ring((x, y): Position, ring: &[Position]) -> bool {
    ring.windows(2)
        .filter(|edge| {
            let ((x1, y1), (x2, y2)) = (edge[0], edge[1]);
            (y1 > y) != (y2 > y) && x < x1 + (y - y1) * (x2 - x1) / (y2 - y1)
        })
        .count()
        % 2
        == 1
}

pub fn point_in_polygons(point: Position, polygons: &[Polygon]) -> bool {
    polygons.iter().any(|polygon| {
        point_in_ring(point, &polygon[0])
            && !polygon[1..].iter().any(|hole| point_in_ring(point, hole))
    })
}

pub fn contains(polygons: &[Polygon], coordinate: GeoCoordinate) -> bool {
    point_in_polygons((coordinate.longitude, coordinate.latitude), polygons)
}

/// Count trees inside a plot boundary (GeoJSON Feature or geometry, WGS84).
pub fn count_trees_in_area(
    tree_points: &[GeoCoordinate],
    plot_boundary: &Value,
) -> Result<AreaCount> {
    let polygons = parse_polygons(plot_boundary)?;
    Ok(count_in_polygons(
        tree_points,
        &polygons,
        plot_id_of(plot_boundary, "aoi"),
    ))
}

pub fn count_in_polygons(
    tree_points: &[GeoCoordinate],
    polygons: &[Polygon],
    plot_id: String,
) -> AreaCount {
    let inside = tree_points
        .iter()
        .filter(|p| contains(polygons, **p))
        .count();
    AreaCount {
        plot_id,
        tree_count: inside,
        outside_count: tree_points.len() - inside,
    }
}

/// Shoelace formula on a local equirectangular projection around `lat0`.
fn ring_area_m2(ring: &[Position], lat0: f64) -> f64 {
    let k = std::f64::consts::PI / 180.0 * EARTH_RADIUS_M;
    let to_xy = |&(lon, lat): &Position| (lon * k * lat0.to_radians().cos(), lat * k);
    let xy: Vec<(f64, f64)> = ring.iter().map(to_xy).collect();
    xy.windows(2)
        .map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1)
        .sum::<f64>()
        .abs()
        / 2.0
}

/// Approximate area in m² of WGS84 polygons (exteriors minus holes).
pub fn polygon_area_m2(polygons: &[Polygon]) -> f64 {
    let latitudes: Vec<f64> = polygons
        .iter()
        .flat_map(|polygon| polygon[0].iter().map(|&(_, lat)| lat))
        .collect();
    let lat0 = latitudes.iter().sum::<f64>() / latitudes.len().max(1) as f64;
    polygons
        .iter()
        .map(|polygon| {
            ring_area_m2(&polygon[0], lat0)
                - polygon[1..]
                    .iter()
                    .map(|hole| ring_area_m2(hole, lat0))
                    .sum::<f64>()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn square() -> Value {
        json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [0.001, 0.0], [0.001, 0.001], [0.0, 0.001], [0.0, 0.0]]]
        })
    }

    fn at(longitude: f64, latitude: f64) -> GeoCoordinate {
        GeoCoordinate {
            latitude,
            longitude,
        }
    }

    #[test]
    fn counts_inside_and_outside_a_plot() {
        let plot =
            json!({"type": "Feature", "properties": {"plot_id": "BLOCK_A1"}, "geometry": square()});
        let count = count_trees_in_area(&[at(0.0005, 0.0005), at(0.002, 0.002)], &plot).unwrap();
        assert_eq!(
            count,
            AreaCount {
                plot_id: "BLOCK_A1".into(),
                tree_count: 1,
                outside_count: 1
            }
        );
    }

    #[test]
    fn empty_plot_is_zero_not_error() {
        assert_eq!(count_trees_in_area(&[], &square()).unwrap().tree_count, 0);
    }

    #[test]
    fn holes_are_excluded() {
        let with_hole = json!({
            "type": "Polygon",
            "coordinates": [
                [[0.0, 0.0], [0.004, 0.0], [0.004, 0.004], [0.0, 0.004], [0.0, 0.0]],
                [[0.001, 0.001], [0.003, 0.001], [0.003, 0.003], [0.001, 0.003], [0.001, 0.001]]
            ]
        });
        let polygons = parse_polygons(&with_hole).unwrap();
        assert!(!contains(&polygons, at(0.002, 0.002)));
        assert!(contains(&polygons, at(0.0005, 0.0005)));
    }

    #[test]
    fn invalid_geometry_is_rejected() {
        let point = json!({"type": "Point", "coordinates": [0, 0]});
        let open_ring = json!({"type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1]]]});
        assert!(matches!(
            parse_polygons(&point),
            Err(PluginError::InvalidGeometry(_))
        ));
        assert!(matches!(
            parse_polygons(&open_ring),
            Err(PluginError::InvalidGeometry(_))
        ));
    }

    #[test]
    fn area_of_a_small_square_near_the_equator() {
        // 0.001° x 0.001° at the equator is about 111.2 m x 111.2 m.
        let area = polygon_area_m2(&parse_polygons(&square()).unwrap());
        assert!((area - 12_364.0).abs() < 50.0, "area was {area}");
    }

    #[test]
    fn plot_id_falls_back_through_id_and_name() {
        assert_eq!(plot_id_of(&json!({"id": 7}), "aoi"), "7");
        assert_eq!(
            plot_id_of(&json!({"properties": {"name": "North"}}), "aoi"),
            "North"
        );
        assert_eq!(plot_id_of(&square(), "aoi"), "aoi");
    }
}
