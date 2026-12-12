//! The frame a flight photo's plugin output lives in.
//!
//! Plugins map pixels onto the photo's *unrotated* footprint: a north-up box
//! centred on the photo (`image_bounds`). The photo itself is that box turned
//! clockwise by the camera heading about its centre. A [`PhotoFrame`] carries
//! what is needed to move plugin output from that box back to the map.

use serde::{Deserialize, Serialize};

const METERS_PER_DEGREE_LAT: f64 = 111_320.0;

/// Centre and turn of one flight photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoFrame {
    /// Photo centre longitude, also the centre of its unrotated box.
    pub center_lon: f64,
    /// Photo centre latitude.
    pub center_lat: f64,
    /// Degrees the photo is turned clockwise from north.
    pub rotation_deg: f64,
}

impl PhotoFrame {
    /// Whether the frame turns anything (a finite angle that is not a
    /// multiple of 360°) and has a usable centre. Pure.
    pub fn is_turned(&self) -> bool {
        self.center_lon.is_finite()
            && self.center_lat.is_finite()
            && self.rotation_deg.is_finite()
            && self.rotation_deg.rem_euclid(360.0) != 0.0
    }

    /// Moves a `[lon, lat]` position from the unrotated box to the map. Pure.
    pub fn to_map(&self, point: [f64; 2]) -> [f64; 2] {
        rotate_lon_lat(point, [self.center_lon, self.center_lat], self.rotation_deg)
    }

    /// Moves a map `[lon, lat]` position into the unrotated box. Pure.
    pub fn to_frame(&self, point: [f64; 2]) -> [f64; 2] {
        rotate_lon_lat(
            point,
            [self.center_lon, self.center_lat],
            -self.rotation_deg,
        )
    }
}

/// Turns `point` by `degrees` clockwise about `center` (both `[lon, lat]`) in
/// a local equirectangular frame, which keeps ground distances and angles
/// over a photo-sized area. Pure.
pub fn rotate_lon_lat(point: [f64; 2], center: [f64; 2], degrees: f64) -> [f64; 2] {
    if !degrees.is_finite() || degrees.rem_euclid(360.0) == 0.0 {
        return point;
    }
    let cos_lat = center[1].to_radians().cos();
    let east = (point[0] - center[0]) * cos_lat;
    let north = point[1] - center[1];
    let (sin, cos) = degrees.to_radians().sin_cos();
    let rotated_east = east * cos + north * sin;
    let rotated_north = -east * sin + north * cos;
    [
        center[0] + rotated_east / cos_lat,
        center[1] + rotated_north,
    ]
}

/// Ground distance in metres between two nearby `[lon, lat]` points. Pure.
pub fn local_distance_m(a: [f64; 2], b: [f64; 2]) -> f64 {
    let cos_lat = ((a[1] + b[1]) / 2.0).to_radians().cos();
    let east = (b[0] - a[0]) * cos_lat * METERS_PER_DEGREE_LAT;
    let north = (b[1] - a[1]) * METERS_PER_DEGREE_LAT;
    east.hypot(north)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12
    }

    #[test]
    fn a_quarter_turn_moves_north_to_east() {
        let center = [110.0, -7.0];
        let north = [110.0, -6.999];
        let east = rotate_lon_lat(north, center, 90.0);
        assert!((east[1] - center[1]).abs() < 1e-12);
        assert!(east[0] > center[0]);
        assert!((local_distance_m(center, east) - local_distance_m(center, north)).abs() < 1e-6);
    }

    #[test]
    fn to_frame_undoes_to_map_and_no_turn_is_identity() {
        let frame = PhotoFrame {
            center_lon: 100.0,
            center_lat: 48.0,
            rotation_deg: 217.0,
        };
        let point = [100.0007, 47.9996];
        assert!(close(frame.to_frame(frame.to_map(point)), point));
        assert!(frame.is_turned());
        let still = PhotoFrame {
            rotation_deg: 360.0,
            ..frame
        };
        assert!(!still.is_turned());
        assert_eq!(still.to_map(point), point);
    }
}
