use vegetation_condition::domain::{
    analyze_color_characteristics, apply_aoi_selector, calculate_green_intensity,
    calculate_mean_canopy_vari, calculate_vari_grid, denormalize_rgb, detect_canopy_chromatic,
    detect_canopy_module4, normalize_rgb, summarize_module4_metrics, validate_mask_dimensions,
    Module4MaskSpec,
};
use vegetation_condition::models::{
    BinaryMask, CanopyFilterConfig, CanopyView, ColorStats, NormalizedRgb, PluginError,
};

#[test]
fn module4_error_mapping_preserves_semantic_variants() {
    let missing = rgb_vegetation::AnalysisError::FileNotFound("missing.jpg".into());
    assert_eq!(
        PluginError::from_module4(missing),
        PluginError::FileNotFound("missing.jpg".into())
    );

    let unsupported = rgb_vegetation::AnalysisError::UnsupportedFormat("bad format".into());
    assert_eq!(
        PluginError::from_module4(unsupported),
        PluginError::Value("bad format".into())
    );
}

#[test]
fn rgb_normalization_roundtrip_and_chromatic_canopy_filter() {
    let raw = rgb_vegetation::RgbArray {
        width: 4,
        height: 1,
        pixels: vec![
            [51.0, 153.0, 51.0],
            [127.5, 127.5, 127.5],
            [252.45, 252.45, 252.45],
            [5.1, 5.1, 5.1],
        ],
    };
    let norm = normalize_rgb(&raw);
    let mask = detect_canopy_chromatic(&norm, &CanopyFilterConfig::canonical());
    assert_eq!(mask.data, vec![1, 0, 0, 0]);

    let back = denormalize_rgb(&norm);
    assert!((back.pixels[0][1] - 153.0).abs() < 1e-6);

    let clipped = apply_aoi_selector(&mask, &[false, true, true, true]);
    assert_eq!(clipped.data, vec![0, 0, 0, 0]);
}

#[test]
fn module4_index_detection_metrics_and_mask_validation() {
    let raw = rgb_vegetation::RgbArray {
        width: 2,
        height: 1,
        pixels: vec![[20.0, 200.0, 20.0], [100.0, 100.0, 100.0]],
    };
    let mask = detect_canopy_module4(
        &raw,
        &Module4MaskSpec {
            method: "ExG".into(),
            threshold: 0.10,
        },
    )
    .expect("ExG canopy mask");
    assert_eq!(mask.data, vec![1, 0]);

    let m4 = summarize_module4_metrics(&raw, &mask);
    assert_eq!(m4.green_coverage_px, 1);
    assert!((m4.mean_green - 150.0).abs() < 1e-9);
    assert_eq!(m4.max_green, 200.0);

    let invalid = detect_canopy_module4(
        &raw,
        &Module4MaskSpec {
            method: "UNKNOWN".into(),
            threshold: 0.10,
        },
    );
    assert!(matches!(invalid, Err(PluginError::Value(_))));

    assert!(validate_mask_dimensions(mask.clone(), (2, 1)).is_ok());
    assert!(validate_mask_dimensions(mask, (4, 1)).is_err());
}

#[test]
fn greenness_vari_grid_and_mean_canopy_intensity() {
    let rgb = NormalizedRgb {
        width: 3,
        height: 1,
        pixels: vec![[0.2, 0.6, 0.1], [0.1, 0.5, 0.1], [0.8, 0.2, 0.2]],
    };
    let canopy = BinaryMask {
        width: 3,
        height: 1,
        data: vec![1, 1, 0],
    };
    let grid = calculate_vari_grid(&rgb, &canopy);
    assert_eq!(grid[2], 0.0);
    assert!((calculate_mean_canopy_vari(&grid, &canopy) - (grid[0] + grid[1]) * 0.5).abs() < 1e-9);

    let view = CanopyView {
        rgb: &rgb,
        canopy: &canopy,
    };
    assert!(calculate_green_intensity(&view, "VARI").is_ok());
    assert!(calculate_green_intensity(&view, "NDVI").is_err());

    let empty_mask = BinaryMask {
        width: 3,
        height: 1,
        data: vec![0, 0, 0],
    };
    assert_eq!(calculate_mean_canopy_vari(&grid, &empty_mask), 0.0);
}

#[test]
fn spectral_color_stats_compute_population_std_and_empty_zeros() {
    let rgb = NormalizedRgb {
        width: 2,
        height: 1,
        pixels: vec![[0.0, 0.2, 0.0], [0.0, 0.4, 0.0]],
    };
    let canopy = BinaryMask {
        width: 2,
        height: 1,
        data: vec![1, 1],
    };
    let stats = analyze_color_characteristics(&rgb, &canopy);
    assert!((stats.mean_g - 0.3).abs() < 1e-9);
    assert!((stats.std_g - 0.1).abs() < 1e-9);

    let empty = BinaryMask {
        width: 2,
        height: 1,
        data: vec![0, 0],
    };
    assert_eq!(
        analyze_color_characteristics(&rgb, &empty),
        ColorStats::zeros()
    );
}
