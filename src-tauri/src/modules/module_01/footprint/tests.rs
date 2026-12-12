use super::*;
use uuid::Uuid;

fn image(gsd_m: Option<f64>, relative: Option<f64>, msl: Option<f64>) -> Image {
    Image {
        id: Uuid::nil(),
        session_id: Uuid::nil(),
        file_path: "a.jpg".to_string(),
        location_lat: Some(-7.0),
        location_lon: Some(110.0),
        captured_at: None,
        gps_altitude_m: msl,
        width: Some(4000),
        height: Some(3000),
        format: Some("jpeg".to_string()),
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: Some(true),
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: relative,
        gsd_m,
        gsd_source: None,
        footprint_bounds: None,
    }
}

#[test]
fn stored_gsd_sets_the_footprint() {
    let bounds = footprint_for(&image(Some(0.02), Some(100.0), None)).unwrap();
    let (w, h) = aap_geo::ground_size_m(bounds);
    assert!((w - 80.0).abs() < 1e-6 && (h - 60.0).abs() < 1e-6);
}

#[test]
fn relative_altitude_wins_over_sea_level_altitude() {
    let relative = footprint_for(&image(None, Some(100.0), Some(900.0))).unwrap();
    let (w, _) = aap_geo::ground_size_m(relative);
    assert!((w - 200.0 * 30f64.to_radians().tan()).abs() < 1e-6);
    let msl_only = footprint_for(&image(None, None, Some(50.0))).unwrap();
    let (w, _) = aap_geo::ground_size_m(msl_only);
    assert!((w - 100.0 * 30f64.to_radians().tan()).abs() < 1e-6);
}

#[test]
fn with_footprint_fills_the_field_and_missing_position_gives_none() {
    let filled = with_footprint(image(Some(0.02), None, None));
    assert_eq!(filled.footprint_bounds, footprint_for(&filled));
    let lost = with_footprint(Image {
        location_lat: None,
        ..image(Some(0.02), None, None)
    });
    assert_eq!(lost.footprint_bounds, None);
}
