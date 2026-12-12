use super::*;

fn input(width: u32, rel: Option<f64>, msl: Option<f64>, focal: Option<u16>) -> GsdInput {
    GsdInput {
        width_px: Some(width),
        relative_altitude_m: rel,
        gps_altitude_m: msl,
        focal_length_35mm: focal,
    }
}

#[test]
fn focal_length_gives_the_width_formula() {
    // Mavic 3: 24 mm equivalent, 5280 px wide, 100 m up.
    let est = estimate_gsd(&input(5280, Some(100.0), None, Some(24))).unwrap();
    assert_eq!(est.source, GsdSource::Focal35mm);
    assert!((est.gsd_m - 100.0 * 36.0 / (24.0 * 5280.0)).abs() < 1e-12);
}

#[test]
fn missing_focal_length_falls_back_to_the_assumed_fov() {
    let est = estimate_gsd(&input(4000, Some(100.0), None, None)).unwrap();
    assert_eq!(est.source, GsdSource::HfovAssumed);
    let expected = 2.0 * 100.0 * 30f64.to_radians().tan() / 4000.0;
    assert!((est.gsd_m - expected).abs() < 1e-12);
}

#[test]
fn relative_altitude_wins_over_gps_altitude() {
    let est = estimate_gsd(&input(4000, Some(50.0), Some(350.0), Some(24))).unwrap();
    assert_eq!(est.source, GsdSource::Focal35mm);
    assert!((est.gsd_m - 50.0 * 36.0 / (24.0 * 4000.0)).abs() < 1e-12);
}

#[test]
fn gps_altitude_is_used_but_flagged() {
    let est = estimate_gsd(&input(4000, None, Some(120.0), Some(24))).unwrap();
    assert_eq!(est.source, GsdSource::GpsAltitudeMsl);
    assert_eq!(est.source.as_str(), "gps_altitude_msl");
}

#[test]
fn sea_level_altitude_above_drone_range_is_rejected() {
    assert_eq!(
        estimate_gsd(&input(4000, None, Some(1200.0), Some(24))),
        None
    );
}

#[test]
fn missing_inputs_give_none() {
    assert_eq!(estimate_gsd(&GsdInput::default()), None);
    assert_eq!(estimate_gsd(&input(0, Some(100.0), None, Some(24))), None);
    assert_eq!(estimate_gsd(&input(4000, None, None, Some(24))), None);
    assert_eq!(estimate_gsd(&input(4000, Some(-5.0), None, Some(24))), None);
}

#[test]
fn implausible_results_are_rejected() {
    // 0.2 m up with a long lens: far below a millimetre per pixel.
    assert_eq!(estimate_gsd(&input(8000, Some(0.2), None, Some(200))), None);
}
