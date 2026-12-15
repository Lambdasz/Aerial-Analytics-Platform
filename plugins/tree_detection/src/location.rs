//! Feature 4 - Tree Location Mapping.
//!
//! Pixel positions become WGS84 from the image center GPS, ground sampling
//! distance and rotation. A flat-earth approximation that holds for a single
//! nadir drone photo a few hundred metres across. Orthomosaics would need the
//! GeoTIFF affine transform instead.

use serde_json::{json, Value};

use crate::model::{Detection, GeoCoordinate, ImageGeoreference, LocatedTree};

pub const OUTPUT_CRS: &str = "EPSG:4326";

fn center(georef: &ImageGeoreference) -> aap_geo::Position {
    (georef.center.longitude, georef.center.latitude)
}

/// Pixel (x right, y down) to latitude/longitude. The metre ↔ degree step is
/// the shared local frame of `aap_geo`.
// Ref: Liu et al. (2022), Drones 6(2), 30 (https://doi.org/10.3390/drones6020030)
//      Direct nadir UAV georeferencing with heading rotation into local East/North offsets and WGS84.
pub fn pixel_to_geo(x: f64, y: f64, georef: &ImageGeoreference) -> GeoCoordinate {
    let right_m = (x - f64::from(georef.width_px) / 2.0) * georef.gsd_m;
    let up_m = (f64::from(georef.height_px) / 2.0 - y) * georef.gsd_m;
    let (sin, cos) = georef.rotation_deg.to_radians().sin_cos();
    let east_m = right_m * cos + up_m * sin;
    let north_m = -right_m * sin + up_m * cos;
    let (longitude, latitude) = aap_geo::offset_m_to_lon_lat(center(georef), east_m, north_m);
    GeoCoordinate {
        latitude,
        longitude,
    }
}

/// Inverse of [`pixel_to_geo`].
// Ref: Liu et al. (2022), Drones 6(2), 30 (https://doi.org/10.3390/drones6020030)
//      Inverse direct georeferencing from WGS84 to rotated UAV image pixel coordinates.
pub fn geo_to_pixel(coord: GeoCoordinate, georef: &ImageGeoreference) -> (f64, f64) {
    let (east_m, north_m) =
        aap_geo::lon_lat_to_offset_m(center(georef), (coord.longitude, coord.latitude));
    let (sin, cos) = georef.rotation_deg.to_radians().sin_cos();
    let right_m = east_m * cos - north_m * sin;
    let up_m = east_m * sin + north_m * cos;
    (
        f64::from(georef.width_px) / 2.0 + right_m / georef.gsd_m,
        f64::from(georef.height_px) / 2.0 - up_m / georef.gsd_m,
    )
}

/// `[min_lon, min_lat, max_lon, max_lat]` of the image corners.
pub fn image_bounds(georef: &ImageGeoreference) -> [f64; 4] {
    let (w, h) = (f64::from(georef.width_px), f64::from(georef.height_px));
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(x, y)| {
        let c = pixel_to_geo(x, y, georef);
        (c.longitude, c.latitude)
    });
    aap_geo::bounds_of_positions(corners).unwrap_or([f64::NAN; 4])
}

// Ref: Liu et al. (2022), Drones 6(2), 30 (https://doi.org/10.3390/drones6020030)
//      Crown ground area = bbox_area_px * GSD^2.
pub fn locate(detection: Detection, georef: &ImageGeoreference) -> LocatedTree {
    let (x, y) = detection.bbox.center();
    LocatedTree {
        center: pixel_to_geo(x, y, georef),
        area_m2: detection.bbox.area_px() * georef.gsd_m.powi(2),
        detection,
    }
}

fn to_feature(tree: &LocatedTree) -> Value {
    let d = &tree.detection;
    json!({
        "type": "Feature",
        "id": d.detection_id,
        "geometry": {
            "type": "Point",
            "coordinates": [tree.center.longitude, tree.center.latitude],
        },
        "properties": {
            "detection_id": d.detection_id,
            "confidence": d.confidence,
            "area_m2": tree.area_m2,
            "bbox_px": [d.bbox.x_min, d.bbox.y_min, d.bbox.x_max, d.bbox.y_max],
        },
    })
}

/// The `tree_points` artifact: one GeoJSON Point Feature per tree, `[lon, lat]`.
pub fn tree_points_geojson(trees: &[LocatedTree]) -> Value {
    json!({
        "type": "FeatureCollection",
        "features": trees.iter().map(to_feature).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BBox;

    fn georef(rotation_deg: f64) -> ImageGeoreference {
        ImageGeoreference {
            center: GeoCoordinate {
                latitude: -1.0,
                longitude: 116.0,
            },
            gsd_m: 1.0,
            width_px: 100,
            height_px: 100,
            rotation_deg,
        }
    }

    fn detection(x: f64, y: f64) -> Detection {
        Detection {
            detection_id: "t".into(),
            bbox: BBox {
                x_min: x,
                y_min: y,
                x_max: x + 10.0,
                y_max: y + 10.0,
            },
            confidence: 0.9,
        }
    }

    #[test]
    fn image_center_maps_to_gps() {
        let tree = locate(detection(45.0, 45.0), &georef(0.0));
        assert!((tree.center.longitude - 116.0).abs() < 1e-12);
        assert!((tree.center.latitude + 1.0).abs() < 1e-12);
        assert_eq!(tree.area_m2, 100.0);
    }

    #[test]
    fn top_of_image_is_north() {
        assert!(locate(detection(45.0, 0.0), &georef(0.0)).center.latitude > -1.0);
    }

    #[test]
    fn geo_to_pixel_inverts_pixel_to_geo_with_rotation() {
        let g = ImageGeoreference {
            gsd_m: 0.05,
            width_px: 1000,
            height_px: 800,
            ..georef(35.0)
        };
        let (x, y) = geo_to_pixel(pixel_to_geo(250.0, 620.0, &g), &g);
        assert!((x - 250.0).abs() < 1e-4 && (y - 620.0).abs() < 1e-4);
    }

    #[test]
    fn image_bounds_enclose_the_center() {
        let [min_lon, min_lat, max_lon, max_lat] = image_bounds(&georef(20.0));
        assert!(min_lon < 116.0 && 116.0 < max_lon);
        assert!(min_lat < -1.0 && -1.0 < max_lat);
    }

    #[test]
    fn geojson_uses_lon_lat_order() {
        let points = tree_points_geojson(&[locate(detection(45.0, 45.0), &georef(0.0))]);
        let coordinates = &points["features"][0]["geometry"]["coordinates"];
        assert!((coordinates[0].as_f64().unwrap() - 116.0).abs() < 1e-12);
        assert_eq!(points["features"][0]["properties"]["bbox_px"][2], 55.0);
    }
}
