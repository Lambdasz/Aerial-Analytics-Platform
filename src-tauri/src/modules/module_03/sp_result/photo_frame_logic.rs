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
        members
            .iter_mut()
            .for_each(|member| rotate_geometry(member, frame));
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
    items
        .iter_mut()
        .for_each(|item| rotate_positions(item, frame));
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
