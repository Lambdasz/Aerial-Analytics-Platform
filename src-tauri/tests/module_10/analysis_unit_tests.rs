use std::collections::BTreeMap;

use serde_json::json;
use uuid::Uuid;

use aerial_analytics_platform_lib::modules::module_10::analysis::{
    assess_spatial_comparability, bounds_for_observation, build_change_visualization, build_report,
    calculate_change_magnitudes, calculate_tree_count_changes, calculate_vegetation_change,
    changed_areas, classify_change_magnitude, compare_before_after, compare_observation_sequence,
    consecutive_pairs, consecutive_windows, coverage_from_image_path, coverage_from_rgb,
    describe_analytical_results, detect_significant_change_areas, diff_masks, filter_areas_by,
    group_by_acquisition_date, identify_land_cover_changes, intersect_bounds, latest_before_after,
    make_magnitude_classifier, observations_from_images, resample_nearest, significant_areas,
    summarize_land_cover_transitions, summarize_magnitudes, summarize_tree_count_changes,
    LandCoverChange, MagnitudeDirection, MagnitudeLevel, ObservationSkipReason,
    SpatialComparability, TreeCountChange, TreeCountDirection, VegetationMask,
    DEFAULT_SIGNIFICANCE_THRESHOLD,
};
use aerial_analytics_platform_lib::modules::module_10::comparisons::{
    delete_for_session, get_comparison, get_comparison_detail, insert_comparison, list_comparisons,
    magnitude_level_name, migrate_comparison_schema, upsert_comparison_detail, NewComparison,
};
use aerial_analytics_platform_lib::modules::module_10::errors::{
    TemporalChangeError, VegetationAnalysisError,
};
use aerial_analytics_platform_lib::modules::module_10::functions::{
    get_change_area_result, get_temporal_change_result, SpatialResultItem,
};
use aerial_analytics_platform_lib::modules::module_10::models::change_result::{
    DensityUnit, Module11TemporalPayload, TypedMetricDelta,
};
use rusqlite::Connection;

use crate::common::fixtures::{dt, observation_model, stored_image, write_green_ratio_png};

#[test]
fn groups_same_day_captures_and_sorts_chronologically() {
    let obs = vec![
        observation_model("/2026-03.jpg", 20, 9),
        observation_model("/2026-01-b.jpg", 10, 14),
        observation_model("/2026-01-a.jpg", 10, 8),
    ];

    let periods = group_by_acquisition_date(&obs);
    assert_eq!(periods.len(), 2);
    assert_eq!(periods[0].date, dt(2026, 1, 10, 0).date());
    assert_eq!(periods[0].observations[0].file_path, "/2026-01-a.jpg");
    assert_eq!(periods[0].observations[1].file_path, "/2026-01-b.jpg");
    assert_eq!(periods[1].date, dt(2026, 1, 20, 0).date());
}

#[test]
fn converts_module1_images_and_flags_missing_timestamps_or_unready() {
    let mut unready = stored_image(Uuid::new_v4(), "/unready.jpg", Some(dt(2026, 1, 10, 9)));
    unready.analysis_ready = Some(false);
    let undated = stored_image(Uuid::new_v4(), "/undated.jpg", None);
    let valid = stored_image(Uuid::new_v4(), "/valid.jpg", Some(dt(2026, 1, 15, 9)));

    let result = observations_from_images(&[undated, valid, unready]);
    assert_eq!(result.observations.len(), 1);
    assert_eq!(result.observations[0].file_path, "/valid.jpg");
    assert_eq!(result.skipped.len(), 2);
    assert_eq!(
        result.skipped[0].reason,
        ObservationSkipReason::MissingCaptureTime
    );
    assert_eq!(
        result.skipped[1].reason,
        ObservationSkipReason::NotAnalysisReady
    );
}

#[test]
fn compares_chronological_periods_and_rejects_reversed_order() {
    let jan = observation_model("/jan.jpg", 10, 8);
    let feb = observation_model("/feb.jpg", 22, 8);
    let comparison = compare_before_after(jan.clone(), feb.clone()).expect("chronological");
    assert_eq!(comparison.interval_days, 12);

    let err = compare_before_after(feb, jan).unwrap_err();
    assert!(matches!(
        err,
        TemporalChangeError::NonChronologicalPeriods { .. }
    ));

    let seq_err = compare_observation_sequence(&[group_by_acquisition_date(&[observation_model(
        "/only.jpg",
        10,
        8,
    )])[0]
        .clone()])
    .unwrap_err();
    assert!(matches!(
        seq_err,
        TemporalChangeError::InsufficientPeriods { found: 1 }
    ));
}

#[test]
fn evaluates_latest_pair_spatial_comparability_and_iterators() {
    let jan_early = observation_model("/jan1.jpg", 5, 8);
    let jan_late = observation_model("/jan2.jpg", 5, 11);
    let feb = observation_model("/feb.jpg", 20, 9);
    let latest = latest_before_after(&[jan_early, jan_late.clone(), feb]).expect("2 dates");
    assert_eq!(latest.before.file_path, jan_late.file_path);

    let a = observation_model("/a.jpg", 1, 9).with_metadata(
        Some(-1.15),
        Some(116.86),
        Some(100.0),
        None,
        None,
    );
    let b = observation_model("/b.jpg", 2, 9).with_metadata(
        Some(-1.1501),
        Some(116.8601),
        Some(100.0),
        None,
        None,
    );
    let far = observation_model("/c.jpg", 3, 9).with_metadata(
        Some(-2.50),
        Some(117.50),
        Some(100.0),
        None,
        None,
    );
    assert!(matches!(
        assess_spatial_comparability(&a, &b, 5000.0),
        SpatialComparability::Comparable { .. }
    ));
    assert!(matches!(
        assess_spatial_comparability(&a, &far, 5000.0),
        SpatialComparability::Disjoint { .. }
    ));
    assert_eq!(
        assess_spatial_comparability(&a, &observation_model("/d.jpg", 4, 9), 5000.0),
        SpatialComparability::Unverified
    );

    assert_eq!(consecutive_pairs(&[1, 2, 3]), vec![(1, 2), (2, 3)]);
    let borrowed: Vec<(&i32, &i32)> = consecutive_windows(&[10, 20, 30]).collect();
    assert_eq!(borrowed, vec![(&10, &20), (&20, &30)]);
}

#[test]
fn calculates_vegetation_coverage_from_rgb_and_files() {
    let mut rgb = vec![0u8; 4 * 3];
    // 2 green pixels, 2 red pixels => 50%
    rgb[1] = 200;
    rgb[4] = 200;
    rgb[6] = 200;
    rgb[9] = 200;
    let cov = coverage_from_rgb(&rgb).expect("rgb coverage");
    assert_eq!(cov.sampled_pixels, 4);
    assert_eq!(cov.vegetation_pixels, 2);
    assert!((cov.coverage_percent - 50.0).abs() < 1e-6);

    let dir = tempfile::tempdir().expect("tempdir");
    let before_path = write_green_ratio_png(dir.path(), "before.png", 10, 6);
    let after_path = write_green_ratio_png(dir.path(), "after.png", 10, 3);
    let before_cov = coverage_from_image_path(&before_path).expect("before png");
    let after_cov = coverage_from_image_path(&after_path).expect("after png");
    let delta =
        calculate_vegetation_change(before_cov.coverage_percent, after_cov.coverage_percent)
            .expect("veg delta");
    assert!((delta.before - 60.0).abs() < 1e-6);
    assert!((delta.after - 30.0).abs() < 1e-6);
    assert!((delta.change - (-30.0)).abs() < 1e-6);

    let oob = calculate_vegetation_change(120.0, 10.0).unwrap_err();
    assert!(matches!(
        oob,
        TemporalChangeError::CoverageOutOfRange { .. }
    ));
}

#[test]
fn analyzes_land_cover_transitions_and_tree_counts_with_pohon_unit() {
    let before_lc = BTreeMap::from([
        ("plot_1".to_string(), "Hutan".to_string()),
        ("plot_2".to_string(), "Semak".to_string()),
    ]);
    let after_lc = BTreeMap::from([
        ("plot_1".to_string(), "Lahan Terbuka".to_string()),
        ("plot_2".to_string(), "Semak".to_string()),
    ]);
    let lc = identify_land_cover_changes(&before_lc, &after_lc).expect("lc");
    assert_eq!(changed_areas(&lc).len(), 1);
    let lc_sum = summarize_land_cover_transitions(&lc);
    assert_eq!(lc_sum.changed_count, 1);
    assert_eq!(lc_sum.transitions.get("Hutan_to_Lahan_Terbuka"), Some(&1));

    let before_tc = BTreeMap::from([("plot_1".to_string(), 100), ("plot_2".to_string(), 50)]);
    let after_tc = BTreeMap::from([("plot_1".to_string(), 80), ("plot_2".to_string(), 55)]);
    let tc = calculate_tree_count_changes(&before_tc, &after_tc).expect("tc");
    assert_eq!(tc[0].unit, "pohon");
    assert_eq!(tc[0].direction, TreeCountDirection::Decreased);
    assert_eq!(tc[0].change, -20);
    assert_eq!(tc[1].direction, TreeCountDirection::Increased);
    let tc_sum = summarize_tree_count_changes(&tc);
    assert_eq!(tc_sum.net_change, -15);
    assert_eq!(tc_sum.increased_count, 1);
    assert_eq!(tc_sum.decreased_count, 1);
}

#[test]
fn classifies_magnitudes_filters_significant_areas_and_summarizes() {
    let custom = make_magnitude_classifier(2.5, 10.0).expect("classifier");
    assert_eq!(custom(2.0).unwrap(), MagnitudeLevel::Low);
    assert_eq!(custom(5.0).unwrap(), MagnitudeLevel::Medium);
    assert_eq!(
        classify_change_magnitude(20.0).unwrap(),
        MagnitudeLevel::High
    );

    let before = BTreeMap::from([("a".to_string(), 75.0), ("b".to_string(), 40.0)]);
    let after = BTreeMap::from([("a".to_string(), 55.0), ("b".to_string(), 42.0)]);
    let mags = calculate_change_magnitudes(&before, &after).expect("mags");
    assert_eq!(mags[0].direction, MagnitudeDirection::Decreased);
    let areas = detect_significant_change_areas(&before, &after, DEFAULT_SIGNIFICANCE_THRESHOLD)
        .expect("areas");
    assert_eq!(significant_areas(&areas).len(), 1);
    assert_eq!(
        filter_areas_by(&areas, |a| a.change.location_id == "b").len(),
        1
    );
    let summary = summarize_magnitudes(&mags);
    assert_eq!(summary.high_count, 1);
    assert_eq!(summary.low_count, 1);
}

#[test]
fn computes_spatial_bounds_intersection_diff_and_contracts() {
    let obs = observation_model("/geo.jpg", 1, 9).with_metadata(
        Some(-1.15),
        Some(116.86),
        Some(100.0),
        Some(400),
        Some(300),
    );
    let bounds = bounds_for_observation(&obs).expect("bounds");
    assert!(intersect_bounds(&bounds, &bounds).is_some());

    let before = VegetationMask {
        width: 2,
        height: 2,
        bounds: [0.0, 0.0, 0.002, 0.002],
        rotation_deg: 0.0,
        data: vec![1, 1, 0, 0],
    };
    let after = VegetationMask {
        width: 2,
        height: 2,
        bounds: [0.0, 0.0, 0.002, 0.002],
        rotation_deg: 0.0,
        data: vec![0, 1, 1, 0],
    };
    let resampled = resample_nearest(&before, before.bounds, 2, 2);
    assert_eq!(resampled, vec![Some(1), Some(1), Some(0), Some(0)]);
    let grid = diff_masks(&before, &after).expect("diff");
    assert_eq!(grid.gain_pixels, 1);
    assert_eq!(grid.loss_pixels, 1);

    let report = build_report(
        &before,
        &after,
        1.0,
        "tinggi".to_string(),
        "layer_x".to_string(),
        "Layer X".to_string(),
    )
    .expect("report");
    assert!(!report.features.is_empty());

    let spatial_contract = get_change_area_result(
        "layer_x".to_string(),
        "Layer X".to_string(),
        vec![SpatialResultItem {
            source: "layer_x".to_string(),
            geometry: json!({"type": "Polygon"}),
            properties: json!({"area_m2": 100}),
        }],
    );
    assert_eq!(spatial_contract.display_preference.display_type, "polygon");

    let tc_contract = get_temporal_change_result(json!({"delta": -5.0}), json!({}), -12);
    assert_eq!(tc_contract.tree_count_delta, -12);

    let viz = build_change_visualization(
        "/b.jpg",
        "/a.jpg",
        vec![LandCoverChange {
            location_id: "loc".into(),
            before: "Hutan".into(),
            after: "Semak".into(),
            changed: true,
        }],
        vec![TreeCountChange {
            location_id: "loc".into(),
            before: 10,
            after: 8,
            change: -2,
            direction: TreeCountDirection::Decreased,
            unit: "pohon".into(),
        }],
        None,
    );
    let summary = describe_analytical_results(&viz.land_cover, &viz.tree_count, None);
    assert!(summary.tree_count_changes[0].contains("-2 pohon"));
}

#[test]
fn converts_density_units_and_persists_comparison_and_detail_records() {
    let ha = DensityUnit::parse("per_ha").expect("per_ha");
    let m2 = DensityUnit::parse("per_m2").expect("per_m2");
    assert!((DensityUnit::convert(200.0, ha, m2) - 0.02).abs() < 1e-6);
    assert!((DensityUnit::convert(0.05, m2, ha) - 500.0).abs() < 1e-6);

    let dir = tempfile::tempdir().expect("tempdir");
    let conn = Connection::open(dir.path().join("unit_comparisons.db")).expect("sqlite");
    migrate_comparison_schema(&conn).expect("schema");
    let inserted = insert_comparison(
        &conn,
        &NewComparison {
            project_id: Some("proj-1".into()),
            before_session_id: "sess-a".into(),
            after_session_id: "sess-b".into(),
            before_image_id: "img-a".into(),
            after_image_id: "img-b".into(),
            before_date: "2026-01-01".into(),
            after_date: "2026-02-01".into(),
            interval_days: 31,
            metric: "vegetation_coverage_percent".into(),
            before_value: 60.0,
            after_value: 45.0,
            delta: -15.0,
            magnitude: 15.0,
            magnitude_level: magnitude_level_name(MagnitudeLevel::High).into(),
        },
    )
    .expect("insert");

    let payload = Module11TemporalPayload {
        integration_status: "pending_external_confirmation".into(),
        vegetation_coverage: TypedMetricDelta {
            metric: "vegetation_coverage_percent".into(),
            unit: "percentage_points".into(),
            before: 60.0,
            after: 45.0,
            delta: -15.0,
            direction: "menurun".into(),
        },
        tree_count: Some(TypedMetricDelta {
            metric: "tree_count".into(),
            unit: "pohon".into(),
            before: 40.0,
            after: 32.0,
            delta: -8.0,
            direction: "berkurang".into(),
        }),
        tree_density: None,
        land_cover_transitions: BTreeMap::new(),
    };
    upsert_comparison_detail(&conn, &inserted.id, &payload).expect("detail");
    let loaded = get_comparison_detail(&conn, &inserted.id)
        .expect("read detail")
        .expect("exists");
    assert_eq!(loaded.tree_count.unwrap().unit, "pohon");
    assert_eq!(
        list_comparisons(&conn, Some("proj-1"), 10).unwrap().len(),
        1
    );
    assert!(get_comparison(&conn, &inserted.id).unwrap().is_some());
    assert_eq!(delete_for_session(&conn, "sess-a").unwrap(), 1);

    let err_conv = VegetationAnalysisError::from(TemporalChangeError::EmptyObservations);
    assert!(!err_conv.to_string().is_empty());
}
