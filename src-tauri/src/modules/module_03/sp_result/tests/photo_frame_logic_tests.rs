//! Pure unit tests (zero I/O) for geometry rotation and raster placement (`photo_frame_logic`).

use serde_json::json;

use crate::models::photo_frame::PhotoFrame;
use crate::modules::module_03::sp_result::photo_frame_logic::{place_raster, rotate_geometry};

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
    // Technical reason for `let mut`: testing the in-place rotation API `rotate_geometry(&mut Value, ...)`.
    let mut point = json!({ "type": "Point", "coordinates": north });
    rotate_geometry(&mut point, &f);
    assert_eq!(point["coordinates"], json!(expected));

    // Technical reason for `let mut`: testing the in-place rotation API `rotate_geometry(&mut Value, ...)`.
    let mut polygon = json!({
        "type": "Polygon",
        "coordinates": [[north, north, north, north]]
    });
    rotate_geometry(&mut polygon, &f);
    assert_eq!(polygon["coordinates"][0][2], json!(expected));

    // Technical reason for `let mut`: testing the in-place rotation API `rotate_geometry(&mut Value, ...)`.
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
    placed
        .iter()
        .zip(bounds)
        .for_each(|(a, b)| assert!((a - b).abs() < 1e-12));
}

#[test]
fn an_off_centre_raster_moves_with_the_photo() {
    // A crop north of the photo centre ends up east of it after a quarter turn.
    let (placed, _) = place_raster([109.9999, -6.9992, 110.0001, -6.9990], &frame(90.0));
    let center = [(placed[0] + placed[2]) / 2.0, (placed[1] + placed[3]) / 2.0];
    assert!((center[1] - -7.0).abs() < 1e-9);
    assert!(center[0] > 110.0);
}
