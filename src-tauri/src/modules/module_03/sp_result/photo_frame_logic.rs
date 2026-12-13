//! Moves plugin output of a flight photo from its unrotated box onto the map.
//!
//! Plugins map pixels onto the north-up `image_bounds` box. When the photo is
//! turned by its camera heading, every coordinate they emit (vector features,
//! and the placement of raster overlays) is turned the same way about the
//! photo centre before it is stored, so results sit on the photo as drawn.

use serde_json::Value;

use crate::models::photo_frame::PhotoFrame;

/// Turns every position inside a GeoJSON geometry value in place. Positions
/// are arrays whose first element is a number; nested arrays are walked.
/// Values that are not geometry coordinates are left alone. Pure (mutates
/// only its argument).
pub fn rotate_geometry(geometry: &mut Value, frame: &PhotoFrame) {
    if let Some(coordinates) = geometry.get_mut("coordinates") {
        rotate_positions(coordinates, frame);
    }
    if let Some(Value::Array(members)) = geometry.get_mut("geometries") {
        for member in members {
            rotate_geometry(member, frame);
        }
    }
}

fn rotate_positions(value: &mut Value, frame: &PhotoFrame) {
    let Value::Array(items) = value else {
        return;
    };
    let lon_lat = match (items.first(), items.get(1)) {
        (Some(Value::Number(lon)), Some(Value::Number(lat))) => lon.as_f64().zip(lat.as_f64()),
        _ => None,
    };
    if let Some((lon, lat)) = lon_lat {
        let [new_lon, new_lat] = frame.to_map([lon, lat]);
        if let (Some(lon), Some(lat)) = (
            serde_json::Number::from_f64(new_lon),
            serde_json::Number::from_f64(new_lat),
        ) {
            items[0] = Value::Number(lon);
            items[1] = Value::Number(lat);
        }
        return;
    }
    for item in items {
        rotate_positions(item, frame);
    }
}

/// Where a raster overlay with unrotated `[min_lon, min_lat, max_lon,
/// max_lat]` bounds goes on the map: a box of the same size around the turned
/// centre, plus the clockwise turn to draw it with about its own centre.
/// Turning about the photo centre is the same as turning about the box's own
/// centre after moving that centre. Pure.
pub fn place_raster(bounds: [f64; 4], frame: &PhotoFrame) -> ([f64; 4], f64) {
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    let center = [(min_lon + max_lon) / 2.0, (min_lat + max_lat) / 2.0];
    let moved = frame.to_map(center);
    let (half_lon, half_lat) = ((max_lon - min_lon) / 2.0, (max_lat - min_lat) / 2.0);
    // The box's longitude span is in degrees at its old latitude; keep its
    // ground width at the new one.
    let half_lon = half_lon * center[1].to_radians().cos() / moved[1].to_radians().cos();
    (
        [
            moved[0] - half_lon,
            moved[1] - half_lat,
            moved[0] + half_lon,
            moved[1] + half_lat,
        ],
        frame.rotation_deg.rem_euclid(360.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn frame(rotation_deg: f64) -> PhotoFrame {
        PhotoFrame {
            center_lon: 110.0,
            center_lat: -7.0,
            rotation_deg,
        }
    }

    #[test]
    fn rotates_points_polygons_and_collections() {
        let f = frame(90.0);
        let north = [110.0, -6.999];
        let expected = f.to_map(north);
        let mut point = json!({ "type": "Point", "coordinates": north });
        rotate_geometry(&mut point, &f);
        assert_eq!(point["coordinates"], json!(expected));

        let mut polygon = json!({
            "type": "Polygon",
            "coordinates": [[north, north, north, north]]
        });
        rotate_geometry(&mut polygon, &f);
        assert_eq!(polygon["coordinates"][0][2], json!(expected));

        let mut collection = json!({
            "type": "GeometryCollection",
            "geometries": [{ "type": "MultiPoint", "coordinates": [north] }]
        });
        rotate_geometry(&mut collection, &f);
        assert_eq!(
            collection["geometries"][0]["coordinates"][0],
            json!(expected)
        );
    }

    #[test]
    fn a_raster_centred_on_the_photo_keeps_its_box_and_gets_the_turn() {
        let bounds = [109.999, -7.001, 110.001, -6.999];
        let (placed, rotation) = place_raster(bounds, &frame(-30.0));
        assert_eq!(rotation, 330.0);
        for (a, b) in placed.iter().zip(bounds) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn an_off_centre_raster_moves_with_the_photo() {
        // A crop north of the photo centre ends up east of it after a quarter turn.
        let (placed, _) = place_raster([109.9999, -6.9992, 110.0001, -6.9990], &frame(90.0));
        let center = [(placed[0] + placed[2]) / 2.0, (placed[1] + placed[3]) / 2.0];
        assert!((center[1] - -7.0).abs() < 1e-9);
        assert!(center[0] > 110.0);
    }
}
