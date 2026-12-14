use serde_json::json;

use vegetation_condition::models::{BinaryMask, CanopyMaskSource, GeoBounds, PipelineConfig};
use vegetation_condition::utils::{
    aoi_ring, canopy_hit_percentage, hsl_to_rgb, number_param, parse_bounds_override,
    parse_canopy_source, parse_pipeline_config, parse_plot_requests, pixel_brightness,
    pixel_chromatic_exg, pixel_rbvi, pixel_vari, resolve_grid_size, rgb_to_hsl, round6,
    round_decimals, safe_pct_round6, safe_percentage, sortable_f64_key,
};

#[test]
fn hsl_matches_primary_green_and_achromatic_gray() {
    let green = rgb_to_hsl(&[0.0, 1.0, 0.0]);
    assert!((green.hue_deg - 120.0).abs() < 1e-6);
    assert!((green.saturation - 1.0).abs() < 1e-6);

    let yellow = rgb_to_hsl(&[1.0, 1.0, 0.0]);
    assert!((yellow.hue_deg - 60.0).abs() < 1e-6);

    let gray = rgb_to_hsl(&[0.5, 0.5, 0.5]);
    assert_eq!((gray.hue_deg, gray.saturation), (0.0, 0.0));
}

#[test]
fn rgb_hsl_roundtrip_recovers_original_rgb() {
    let sample = [0.24, 0.72, 0.36];
    let back = hsl_to_rgb(&rgb_to_hsl(&sample));
    assert!((back[0] - sample[0]).abs() < 1e-5);
    assert!((back[1] - sample[1]).abs() < 1e-5);
    assert!((back[2] - sample[2]).abs() < 1e-5);
}

#[test]
fn spectral_pixel_primitives_handle_boundaries_and_zeros() {
    let zero_vari = pixel_vari(&[0.0, 0.0, 0.0]);
    assert!(zero_vari.is_finite());
    assert!((-1.0..=1.0).contains(&zero_vari));

    let healthy_vari = pixel_vari(&[0.2, 0.6, 0.1]);
    assert!((healthy_vari - (0.4 / 0.7)).abs() < 1e-9);

    assert!((pixel_rbvi(&[0.6, 0.4, 0.2]) - 0.5).abs() < 1e-5);
    assert!((pixel_chromatic_exg(&[0.2, 0.6, 0.2]) - 0.8).abs() < 1e-5);
    assert!((pixel_brightness(&[0.3, 0.6, 0.9]) - 0.6).abs() < 1e-6);
}

#[test]
fn math_helpers_round_and_avoid_zero_division() {
    assert_eq!(round_decimals(12.3456, 2), 12.35);
    assert_eq!(round6(0.123456789), 0.123457);
    assert_eq!(safe_percentage(10, 0), 0.0);
    assert!((safe_percentage(1, 4) - 25.0).abs() < 1e-9);
    assert_eq!(safe_pct_round6(1, 3), 33.333333);

    let hits = BinaryMask {
        width: 4,
        height: 1,
        data: vec![1, 0, 1, 0],
    };
    let canopy = BinaryMask {
        width: 4,
        height: 1,
        data: vec![1, 1, 1, 0],
    };
    assert!((canopy_hit_percentage(&hits, &canopy) - (200.0 / 3.0)).abs() < 1e-6);
}

#[test]
fn sortable_f64_key_orders_negative_and_positive_deterministically() {
    assert!(sortable_f64_key(-10.0) < sortable_f64_key(-0.5));
    assert!(sortable_f64_key(-0.5) < sortable_f64_key(0.0));
    assert!(sortable_f64_key(0.0) < sortable_f64_key(0.25));
    assert!(sortable_f64_key(0.25) < sortable_f64_key(1.0));
}

#[test]
fn parameter_parsers_handle_valid_and_invalid_inputs() {
    assert_eq!(
        number_param(&json!({ "grid_size": "8" }), ("grid_size", 4.0)),
        8.0
    );
    assert_eq!(
        parse_pipeline_config(&json!({}))
            .expect("canonical config")
            .thresholds,
        PipelineConfig::canonical().thresholds
    );
    assert!(parse_pipeline_config(&json!({
        "threshold_vigorous": 0.1,
        "threshold_moderate": 0.3
    }))
    .is_err());

    let m4 = parse_canopy_source(&json!({
        "mask_source": "module4",
        "module4_method": "VARI",
        "module4_threshold": 0.05
    }))
    .expect("module4 source");
    assert_eq!(
        m4,
        CanopyMaskSource::Module4Index {
            method: "VARI".into(),
            threshold: 0.05
        }
    );
    assert!(parse_canopy_source(&json!({ "mask_source": "file", "mask_path": "" })).is_err());
    assert!(parse_canopy_source(&json!({ "mask_source": "invalid_mode" })).is_err());

    // Inverted or empty ranges would silently report 0% canopy / yellowing as a success.
    assert!(
        parse_canopy_source(&json!({ "min_brightness": 1.0, "max_brightness": 0.95 })).is_err()
    );
    assert!(parse_canopy_source(&json!({ "min_brightness": 0.5, "max_brightness": 0.5 })).is_err());
    assert!(
        parse_canopy_source(&json!({ "min_brightness": "0.1", "max_brightness": "0.9" })).is_ok()
    );
    // Brightness only applies to the automatic mask, so other sources ignore it.
    assert!(parse_canopy_source(&json!({
        "mask_source": "module4",
        "min_brightness": 1.0,
        "max_brightness": 0.0
    }))
    .is_ok());
    assert!(parse_pipeline_config(&json!({
        "yellowing_hue_min": 360,
        "yellowing_hue_max": 75
    }))
    .is_err());
    assert!(parse_pipeline_config(&json!({
        "yellowing_hue_min": 60,
        "yellowing_hue_max": 60
    }))
    .is_ok());

    assert_eq!(
        parse_bounds_override(&json!({ "image_bounds": "[1, 2, 3, 4]" })),
        Some(GeoBounds([1.0, 2.0, 3.0, 4.0]))
    );
    assert!(parse_bounds_override(&json!({ "image_bounds": "[4, 2, 3, 1]" })).is_none());

    let aoi_payload = json!({
        "aoi": {
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]]
            }
        }
    });
    assert_eq!(aoi_ring(&aoi_payload).map(|r| r.len()), Some(3));

    let plots = json!({
        "plots": "[{\"plot_id\":\"A\",\"polygon\":[[0,0],[1,0],[1,1]]}]"
    });
    assert_eq!(parse_plot_requests(&plots).map(|v| v.len()), Ok(1));
    assert!(parse_plot_requests(&json!({ "plots": "" }))
        .expect("empty plots")
        .is_empty());
    let broken = json!({
        "plots": "[{\"plot_id\":\"P1\",\"polygon\":[[0,0]]}]"
    });
    assert!(parse_plot_requests(&broken).is_err());

    assert_eq!(resolve_grid_size(&json!({}), true), 1);
    assert_eq!(resolve_grid_size(&json!({}), false), 4);
    assert_eq!(resolve_grid_size(&json!({ "grid_size": 0 }), true), 1);
    assert_eq!(resolve_grid_size(&json!({ "grid_size": 0 }), false), 4);
    assert_eq!(resolve_grid_size(&json!({ "grid_size": 2 }), true), 2);
}
