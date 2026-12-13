//! Camera heading used to orient a photo's ground footprint.
//!
//! The standard tag is EXIF `GPSImgDirection`, but most DJI mapping drones
//! leave it out and record the direction in XMP instead. The heading stored
//! on an image row therefore falls back, in order, to
//! `GPSImgDirection` → `GimbalYawDegree` (where the camera points) →
//! `FlightYawDegree` (where the aircraft points, which is the camera's
//! direction on a fixed nadir mount). All are degrees clockwise from true
//! north; the result is normalised to `[0, 360)`.

use crate::models::ImageMetadata;

/// Heading of the camera in degrees clockwise from true north, in `[0, 360)`,
/// or `None` when the image records no direction.
///
/// # Purity
///
/// Pure.
pub fn camera_heading_deg(metadata: &ImageMetadata) -> Option<f64> {
    metadata
        .heading_deg
        .filter(|value| value.is_finite())
        .or_else(|| finite(metadata.gimbal_yaw_degree))
        .or_else(|| finite(metadata.flight_yaw_degree))
        .map(|value| value.rem_euclid(360.0))
}

fn finite(value: Option<f32>) -> Option<f64> {
    value.map(f64::from).filter(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_gps_img_direction() {
        let metadata = ImageMetadata {
            heading_deg: Some(10.0),
            gimbal_yaw_degree: Some(20.0),
            flight_yaw_degree: Some(30.0),
            ..ImageMetadata::default()
        };
        assert_eq!(camera_heading_deg(&metadata), Some(10.0));
    }

    #[test]
    fn falls_back_to_gimbal_then_flight_yaw() {
        let gimbal = ImageMetadata {
            gimbal_yaw_degree: Some(-90.0),
            flight_yaw_degree: Some(30.0),
            ..ImageMetadata::default()
        };
        assert_eq!(camera_heading_deg(&gimbal), Some(270.0));

        let flight = ImageMetadata {
            flight_yaw_degree: Some(-179.5),
            ..ImageMetadata::default()
        };
        assert_eq!(camera_heading_deg(&flight), Some(180.5));
    }

    #[test]
    fn skips_non_finite_values_and_reports_none_without_any_tag() {
        let metadata = ImageMetadata {
            heading_deg: Some(f64::NAN),
            gimbal_yaw_degree: Some(f32::INFINITY),
            flight_yaw_degree: Some(360.0),
            ..ImageMetadata::default()
        };
        assert_eq!(camera_heading_deg(&metadata), Some(0.0));
        assert_eq!(camera_heading_deg(&ImageMetadata::default()), None);
    }
}
