use serde_json::json;

use super::*;
use crate::domain::analysis::{detect_vegetation, visualize_detection};

fn img(pixels: Vec<[f64; 3]>) -> RgbArray {
    RgbArray {
        width: pixels.len(),
        height: 1,
        pixels,
    }
}

#[test]
fn exg_detects_green_not_gray() {
    let rgb = img(vec![
        [10.0, 200.0, 10.0],
        [100.0, 100.0, 100.0],
        [0.0, 0.0, 0.0],
    ]);
    let idx = calculate_vegetation_index(&rgb, "ExG").unwrap();
    assert_eq!(apply_threshold(&idx, "ExG", 0.10).unwrap(), vec![1, 0, 0]);
}

#[test]
fn unknown_method_and_bad_threshold_fail() {
    assert!(calculate_vegetation_index(&img(vec![]), "XYZ").is_err());
    assert!(apply_threshold(&[0.5], "ExG", 1.5).is_err());
}

#[test]
fn vari_is_clamped_and_stable() {
    let rgb = img(vec![[0.0, 10.0, 0.0], [5.0, 5.0, 10.0]]);
    let idx = calculate_vegetation_index(&rgb, "VARI").unwrap();
    assert_eq!(idx, vec![1.0, 0.0]);
}

#[test]
fn green_stats_use_population_std() {
    let s = analyze_green_pixels(&img(vec![[0.0, 2.0, 0.0], [0.0, 4.0, 0.0]]));
    assert_eq!((s.mean_green, s.std_green, s.max_green), (3.0, 1.0, 4.0));
}

#[test]
fn overlay_tints_only_masked_pixels() {
    let rgb = img(vec![[100.0, 100.0, 100.0], [100.0, 100.0, 100.0]]);
    let out = visualize_detection(&rgb, &[1, 0]).unwrap();
    assert_eq!(out, vec![60, 162, 60, 100, 100, 100]);
    assert!(visualize_detection(&rgb, &[1]).is_err());
}

#[test]
fn exr_flags_green_below_the_negated_threshold() {
    let rgb = img(vec![[40.0, 160.0, 40.0], [160.0, 100.0, 70.0]]);
    let index = calculate_vegetation_index(&rgb, "ExR").unwrap();
    assert!(index[0] < 0.0 && index[1] > 0.0);
    assert_eq!(apply_threshold(&index, "ExR", 0.0).unwrap(), vec![1, 0]);
}

#[test]
fn vdvi_rgri_and_rgbvi_detect_vegetation_and_handle_zero_denominators() {
    let rgb = img(vec![
        [10.0, 200.0, 10.0],
        [100.0, 100.0, 100.0],
        [0.0, 0.0, 0.0],
        [200.0, 0.0, 0.0],
    ]);

    assert_eq!(default_threshold("VDVI"), Some(0.04));
    assert_eq!(default_threshold("RGRI"), Some(0.63));
    assert_eq!(default_threshold("RGBVI"), Some(0.0));

    let vdvi = calculate_vegetation_index(&rgb, "VDVI").unwrap();
    assert_eq!(vdvi[1], 0.0);
    assert_eq!(vdvi[2], 0.0);
    assert_eq!(
        apply_threshold(&vdvi, "VDVI", 0.04).unwrap(),
        vec![1, 0, 0, 0]
    );

    let rgri = calculate_vegetation_index(&rgb, "RGRI").unwrap();
    assert!(rgri[0] < 0.63);
    assert_eq!(rgri[1], 1.0);
    assert!(rgri[2].is_infinite() && rgri[3].is_infinite());
    assert_eq!(
        apply_threshold(&rgri, "RGRI", 0.63).unwrap(),
        vec![1, 0, 0, 0]
    );

    let rgbvi = calculate_vegetation_index(&rgb, "RGBVI").unwrap();
    assert_eq!(rgbvi[1], 0.0);
    assert_eq!(rgbvi[2], 0.0);
    assert_eq!(rgbvi[3], 0.0);
    assert_eq!(
        apply_threshold(&rgbvi, "RGBVI", 0.0).unwrap(),
        vec![1, 0, 0, 0]
    );
}

#[test]
fn bounds_follow_the_aoi_polygon() {
    let payload = json!({"aoi": {"geometry": {
        "type": "Polygon",
        "coordinates": [[[1.0, 2.0], [3.0, 0.5], [2.0, 4.0], [1.0, 2.0]]]
    }}});
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    assert_eq!(request.bounds(4000, 3000), Some(vec![1.0, 0.5, 3.0, 4.0]));
}

#[test]
fn parallel_detection_preserves_mask_overlay_and_statistics() {
    let pixel_pair = [[10.0, 200.0, 10.0], [100.0, 100.0, 100.0]];
    let pairs = 5_001;
    let rgb = img(pixel_pair.repeat(pairs));
    let expected_mask = [1, 0].repeat(pairs);
    let expected_overlay = [6, 222, 6, 100, 100, 100].repeat(pairs);
    let analyze = |threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| {
                let outputs = ["ExG", "ExR", "VARI", "VDVI", "RGRI", "RGBVI"].map(|method| {
                    let threshold = default_threshold(method).unwrap();
                    let index = calculate_vegetation_index(&rgb, method).unwrap();
                    let mask = detect_vegetation(&rgb, method, threshold).unwrap();
                    assert_eq!(mask, apply_threshold(&index, method, threshold).unwrap());
                    assert_eq!(mask, expected_mask);
                    assert_eq!(count_green_pixels(&mask), pairs);
                    assert_eq!(visualize_detection(&rgb, &mask).unwrap(), expected_overlay);
                    mask
                });
                (outputs, analyze_green_pixels(&rgb))
            })
    };

    let serial = analyze(1);
    assert_eq!(serial, analyze(4));
    assert_eq!(
        serial.1,
        GreenStats {
            mean_green: 150.0,
            std_green: 50.0,
            max_green: 200.0
        },
    );
}

#[test]
fn app_gsd_wins_over_the_altitude_estimate() {
    let payload = json!({"target": {"metadata": {
        "gps": {"lat": 0.0, "lon": 100.0},
        "resolution": [4000, 3000],
        "relative_altitude": 100.0,
        "focal_length_35mm": 24.0,
        "gsd_m": 0.02
    }}});
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    assert_eq!(request.gsd_m(4000), Some(0.02));
    let (width_m, height_m) =
        aap_geo::ground_size_m(request.bounds(4000, 3000).unwrap().try_into().unwrap());
    assert!((width_m - 80.0).abs() < 1e-6 && (height_m - 60.0).abs() < 1e-6);
}

#[test]
fn app_gsd_alone_is_enough_for_gps_bounds() {
    let payload = json!({"target": {"metadata": {
        "gps": {"lat": 0.0, "lon": 100.0},
        "resolution": [4000, 3000],
        "gsd_m": 0.02
    }}});
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    assert!(request.bounds(4000, 3000).is_some());
}

#[test]
fn app_footprint_wins_over_gps_and_parameters_win_over_it() {
    let metadata = json!({
        "resolution": [4000, 3000],
        "gps": {"lat": 0.0, "lon": 100.0},
        "gsd_m": 0.02,
        "bounds": [99.9, -0.1, 100.1, 0.1]
    });
    let payload = json!({"target": {"metadata": metadata}});
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    assert_eq!(
        request.bounds(4000, 3000),
        Some(vec![99.9, -0.1, 100.1, 0.1])
    );
    let payload = json!({
        "target": {"metadata": metadata},
        "parameters": {"image_bounds": "[1, 2, 3, 4]"}
    });
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    assert_eq!(request.bounds(4000, 3000), Some(vec![1.0, 2.0, 3.0, 4.0]));
}

#[test]
fn altitude_estimates_the_gsd_when_the_app_sends_none() {
    let payload = json!({"target": {"metadata": {
        "gps": {"lat": 0.0, "lon": 100.0},
        "relative_altitude": 100.0
    }}});
    let request = crate::payload::AnalysisRequest::from_payload(&payload);
    let ground_width_m = 2.0 * 100.0 * 30.0_f64.to_radians().tan();
    assert!((request.gsd_m(4000).unwrap() - ground_width_m / 4000.0).abs() < 1e-12);
    assert!(request.bounds(4000, 3000).is_some());
}
