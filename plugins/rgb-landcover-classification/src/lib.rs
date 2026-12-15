//! Module 8: RGB Land-Cover Classification — Functional Core (Rust) + ONNX Shell.

pub mod geo;
pub mod health;
pub mod inference;
pub mod params;
pub mod paths;
pub mod pipeline;
pub mod plots;
pub mod refinement;
pub mod scale;
pub mod statistics;
pub mod tiling;
pub mod types;
pub mod vector;

#[cfg(test)]
mod tests {
    use crate::params::{parse_classes, parse_image_bounds, validate_parameters};
    use crate::pipeline::run_functional_core;
    use crate::refinement::{apply_confidence_threshold, apply_spectral_refinement, smooth_label_mask};
    use crate::scale::{resolve_gsd, ScaleMetadata};
    use crate::statistics::calculate_metrics;
    use crate::tiling::{make_blend_window, normalize_rgb_nchw, softmax_chw, tile_starts};
    use crate::types::{
        default_classes, format_unix_timestamp, PreprocessingSpec, ScaleConfidence, ScaleSource,
        Timezone,
    };
    use serde_json::json;

    #[test]
    fn validates_parameters_and_rejects_invalid_backbone() {
        let ok = validate_parameters(&json!({ "backbone": "xception", "min_confidence": 0.6 }));
        assert!(ok.is_ok());

        let bad = validate_parameters(&json!({ "backbone": "resnet50" }));
        assert!(bad.is_err());

        let bad_overlap = validate_parameters(&json!({ "tile_size": 64, "tile_overlap": 64 }));
        assert!(bad_overlap.is_err());

        assert!(validate_parameters(&json!({ "tile_size": -10 })).is_err());
        assert!(validate_parameters(&json!({ "grid_rows": -1, "grid_cols": 2 })).is_err());
    }

    #[test]
    fn validates_custom_classes_and_image_bounds() {
        assert_eq!(parse_classes("").unwrap().len(), 5);
        assert!(parse_classes(r##"[{"id":1,"name":"only_one","color":"#112233"}]"##).is_err());

        let bounds = parse_image_bounds("116.85,-1.242,116.852,-1.240").unwrap();
        assert_eq!(bounds, Some([116.85, -1.242, 116.852, -1.240]));
        assert!(parse_image_bounds("120.0,1.0,110.0,2.0").is_err());
    }

    #[test]
    fn tiling_and_normalization_are_pure_and_deterministic() {
        assert_eq!(tile_starts(100, 64, 16), vec![0, 36]);
        assert_eq!(tile_starts(50, 64, 16), vec![0]);

        let blend = make_blend_window(4, 4, 1);
        assert_eq!(blend.len(), 16);
        assert!(blend[5] > blend[0]);

        let rgb = vec![255, 0, 128];
        let nchw = normalize_rgb_nchw(&rgb, 1, 1, &PreprocessingSpec { scale: 255.0, mean: None, std: None });
        assert!((nchw[0] - 1.0).abs() < 1e-6);
        assert!(nchw[1].abs() < 1e-6);
        assert!((nchw[2] - 128.0 / 255.0).abs() < 1e-5);

        let probs = softmax_chw(&[1.0, 1.0, 1.0, 1.0, 1.0], 5, 1);
        assert!((probs.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn spectral_refinement_suppresses_false_water() {
        // 2x2: green vegetation, red roof, warm tan soil, bright blue tin roof
        let rgb = vec![
            55, 135, 50, 210, 95, 100,
            180, 145, 95, 85, 165, 235,
        ];
        // Model falsely predicts water (class index 2) everywhere
        let probs: Vec<f32> = [0.10_f32, 0.08, 0.70, 0.08, 0.04]
            .into_iter()
            .flat_map(|v| std::iter::repeat_n(v, 4))
            .collect();
        let refined = apply_spectral_refinement(&probs, &rgb, 5, 4);
        let (labels, _) = apply_confidence_threshold(&refined, 5, 4, 0.2);
        assert_eq!(labels, vec![1, 4, 2, 4]);
    }

    #[test]
    fn smooth_label_mask_removes_isolated_speckle() {
        let noisy = vec![
            1, 1, 1,
            1, 4, 1,
            1, 1, 1,
        ];
        let clean = smooth_label_mask(&noisy, 3, 3, 5);
        assert_eq!(clean[4], 1);
    }

    #[test]
    fn scale_resolution_follows_priority_cascade() {
        let explicit = resolve_gsd(0.25, &ScaleMetadata::default());
        assert_eq!(explicit.gsd_m_per_px, Some(0.25));
        assert_eq!(explicit.source, ScaleSource::ExplicitParameter);
        assert_eq!(explicit.confidence, ScaleConfidence::Measured);

        let optics = resolve_gsd(
            0.0,
            &ScaleMetadata {
                width: 5472,
                height: 3648,
                altitude_m: Some(100.0),
                sensor_width_mm: Some(13.2),
                focal_length_mm: Some(8.8),
                ..Default::default()
            },
        );
        assert_eq!(optics.source, ScaleSource::OpticsMetadata);
        assert!((optics.gsd_m_per_px.unwrap() - 0.027412).abs() < 1e-4);
        let app = resolve_gsd(
            0.0,
            &ScaleMetadata {
                width: 5472,
                height: 3648,
                altitude_m: Some(100.0),
                sensor_width_mm: Some(13.2),
                focal_length_mm: Some(8.8),
                app_gsd_m: Some(0.02),
                ..Default::default()
            },
        );
        assert_eq!(app.source, ScaleSource::AppMetadata);
        assert_eq!(app.gsd_m_per_px, Some(0.02));
        // An explicit parameter still wins over the app value.
        let explicit_over_app = resolve_gsd(
            0.25,
            &ScaleMetadata {
                app_gsd_m: Some(0.02),
                ..Default::default()
            },
        );
        assert_eq!(explicit_over_app.source, ScaleSource::ExplicitParameter);
    }

    #[test]
    fn end_to_end_functional_core_produces_metrics_and_rgba_mask() {
        let params = validate_parameters(&json!({
            "gsd_m_per_px": 0.5,
            "min_confidence": 0.5,
            "spectral_refinement": false,
        }))
        .unwrap();

        // 2x2: two vegetation, one bare_soil, one below threshold
        let probs = vec![
            0.9, 0.8, 0.1, 0.2, // vegetation
            0.05, 0.05, 0.8, 0.2, // bare_soil
            0.02, 0.05, 0.05, 0.2, // water
            0.02, 0.05, 0.03, 0.2, // built_up
            0.01, 0.05, 0.02, 0.2, // other
        ];
        let rgb = vec![0u8; 4 * 3];
        let mask = vec![true, true, true, false];
        let out = run_functional_core(&probs, &rgb, &mask, 2, 2, &params, &ScaleMetadata::default());

        assert_eq!(out.metrics["total_pixels_analyzed"], json!(3));
        assert_eq!(out.metrics["vegetation_area_m2"], json!(0.5));
        assert_eq!(out.metrics["bare_soil_area_m2"], json!(0.25));
        assert_eq!(out.rgba_mask.len(), 16);

        let direct = calculate_metrics(&[1, 1, 2, 0], &mask, Some(0.5), &default_classes());
        assert_eq!(direct["vegetation_area_m2"], json!(0.5));
    }

    #[test]
    fn geo_rasterizes_polygon_holes_wgs84_and_bbox() {
        use crate::geo::{rasterize_geometry_mask, resolve_wgs84_georeference};

        // 4x4 outer minus 2x2 center hole = 12 pixels
        let hole_aoi = json!({
            "type": "geojson_polygon",
            "geometry": {
                "type": "Polygon",
                "coordinates": [
                    [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]],
                    [[1, 1], [3, 1], [3, 3], [1, 3], [1, 1]]
                ]
            }
        });
        let mask = rasterize_geometry_mask(&hole_aoi, 4, 4, None).unwrap();
        assert_eq!(mask.iter().filter(|&&b| b).count(), 12);

        // WGS84 left-half AOI
        let meta = json!({ "georeference": { "crs": "EPSG:4326", "bounds": [100.0, -2.0, 104.0, 2.0] } });
        let georef = resolve_wgs84_georeference(&meta, None, None, false, 4, 4).unwrap();
        let wgs_aoi = json!({
            "type": "Polygon",
            "coordinates": [[[100.0, 2.0], [102.0, 2.0], [102.0, -2.0], [100.0, -2.0], [100.0, 2.0]]]
        });
        let wgs_mask = rasterize_geometry_mask(&wgs_aoi, 4, 4, Some(&georef)).unwrap();
        assert_eq!(wgs_mask.iter().filter(|&&b| b).count(), 8);

        // geojson_bbox
        let bbox_mask =
            rasterize_geometry_mask(&json!({"type": "geojson_bbox", "bbox": [1, 1, 3, 3]}), 4, 4, None)
                .unwrap();
        assert_eq!(bbox_mask.iter().filter(|&&b| b).count(), 4);
    }

    #[test]
    fn plots_analyze_and_auto_grid_compare_subareas() {
        use crate::plots::{analyze_plots, build_grid_plots, parse_plots};

        let labels = vec![
            1, 1, 2, 2,
            1, 1, 2, 2,
            3, 3, 4, 4,
            3, 3, 4, 4,
        ];
        let confs = vec![0.9_f32; 16];
        let mask = vec![true; 16];
        let grid = build_grid_plots(4, 4, 2, 2, None);
        assert_eq!(grid.len(), 4);

        let report = analyze_plots(&labels, &confs, &mask, &grid, &default_classes(), Some(1.0), 4, 4, None)
            .unwrap();
        assert_eq!(report.plot_count, 4);
        assert_eq!(report.plots[0].dominant_class.as_deref(), Some("vegetation"));
        assert_eq!(report.plots[1].dominant_class.as_deref(), Some("bare_soil"));
        assert_eq!(report.plots[2].dominant_class.as_deref(), Some("water"));
        assert_eq!(report.plots[3].dominant_class.as_deref(), Some("built_up"));
        assert_eq!(report.comparison.by_class["vegetation"].highest_plot, "grid_r1_c1");
        assert_eq!(report.comparison.by_class["vegetation"].range_pct, 100.0);

        assert!(parse_plots(r#"{"type":"Invalid"}"#).is_err());
    }

    #[test]
    fn vector_traces_donut_holes_and_transforms_to_wgs84() {
        use crate::geo::GeoReference;
        use crate::vector::{build_boundary_geojson, georeference_boundary};

        let donut = vec![
            1, 1, 1,
            1, 0, 1,
            1, 1, 1,
        ];
        let boundary = build_boundary_geojson(
            &donut,
            &default_classes()[..1],
            &[true; 9],
            3,
            3,
            Some(2.0),
        );
        let feats = boundary["features"].as_array().unwrap();
        assert_eq!(feats.len(), 1);
        assert_eq!(feats[0]["properties"]["area_px"], json!(8));
        assert_eq!(feats[0]["properties"]["area_m2"], json!(32.0));
        // Outer ring + 1 hole ring
        assert_eq!(feats[0]["geometry"]["coordinates"].as_array().unwrap().len(), 2);

        let georef = GeoReference {
            crs: "EPSG:4326".into(),
            bounds: [100.0, -3.0, 103.0, 0.0],
        };
        let transformed = georeference_boundary(&boundary, &georef, 3, 3).unwrap();
        assert_eq!(transformed["coordinate_system"], json!("WGS84"));
        assert_eq!(transformed["crs"], json!("EPSG:4326"));
    }

    #[test]
    fn timezone_defaults_to_balikpapan_wita_and_formats_iso8601() {
        let default_params = validate_parameters(&json!({})).unwrap();
        assert_eq!(default_params.timezone, Timezone::AsiaMakassar);
        assert_eq!(format_unix_timestamp(0, Timezone::Utc), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_timestamp(0, Timezone::AsiaMakassar),
            "1970-01-01T08:00:00+08:00"
        );
        assert_eq!(
            format_unix_timestamp(0, Timezone::AsiaJakarta),
            "1970-01-01T07:00:00+07:00"
        );
        assert_eq!(
            format_unix_timestamp(0, Timezone::AsiaJayapura),
            "1970-01-01T09:00:00+09:00"
        );
        assert_eq!(Timezone::parse("balikpapan").unwrap(), Timezone::AsiaMakassar);
        assert!(Timezone::parse("Europe/Berlin").is_err());
    }
}
