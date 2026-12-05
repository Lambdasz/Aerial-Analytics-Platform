use aerial_analytics_platform_lib::modules::module_10::services::tree_count_service::{
    evaluate_session_pair_trees, parse_and_validate_tree_run, TreeEvaluationOutcome,
    TREE_DETECTION_PLUGIN_ID,
};

use crate::common::fixtures::make_tree_run;

#[test]
fn valid_module7_success_computes_tree_count_delta_and_pohon_unit() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        120,
        10_000.0,
        120.0,
        "per_ha",
    );
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        95,
        10_000.0,
        95.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Available(bundle) => {
            assert_eq!(bundle.changes.len(), 1);
            assert_eq!(bundle.changes[0].unit, "pohon");
            assert_eq!(bundle.changes[0].change, -25);
            assert_eq!(bundle.metric_delta.unit, "pohon");
            assert_eq!(bundle.metric_delta.delta, -25.0);
            assert_eq!(bundle.metric_delta.direction, "berkurang");
        }
        TreeEvaluationOutcome::Unavailable { reason } => {
            panic!("expected available outcome, got unavailable: {reason}")
        }
    }
}

#[test]
fn valid_zero_tree_count_with_success_is_preserved_not_unavailable() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.4,
        0,
        5_000.0,
        0.0,
        "per_ha",
    );
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.4,
        14,
        5_000.0,
        28.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site Zero", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Available(bundle) => {
            assert_eq!(bundle.changes[0].before, 0);
            assert_eq!(bundle.changes[0].after, 14);
            assert_eq!(bundle.changes[0].change, 14);
            assert_eq!(bundle.summary.total_before, 0);
        }
        TreeEvaluationOutcome::Unavailable { reason } => {
            panic!("zero count with success should be valid, got: {reason}")
        }
    }
}

#[test]
fn rejects_wrong_plugin_id_such_as_mock_rust() {
    let wrong_plugin = make_tree_run(
        "img-b",
        "mock_rust",
        "success",
        "yolo11-tree",
        0.35,
        42,
        10_000.0,
        42.0,
        "per_ha",
    );
    let valid_after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        40,
        10_000.0,
        40.0,
        "per_ha",
    );

    assert!(parse_and_validate_tree_run("Before", "img-b", &wrong_plugin).is_err());
    match evaluate_session_pair_trees("Site A", "img-b", &[wrong_plugin], "img-a", &[valid_after]) {
        TreeEvaluationOutcome::Unavailable { reason } => {
            assert!(
                reason.contains("tree-detection-counting")
                    || reason.contains("Missing")
                    || reason.contains("not available")
            );
        }
        TreeEvaluationOutcome::Available(_) => panic!("mock_rust must not be treated as Module 7"),
    }
}

#[test]
fn rejects_warning_execution_status() {
    let before_warn = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "warning",
        "yolo11-tree",
        0.35,
        50,
        10_000.0,
        50.0,
        "per_ha",
    );
    let after_ok = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        45,
        10_000.0,
        45.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before_warn], "img-a", &[after_ok]) {
        TreeEvaluationOutcome::Unavailable { reason } => {
            assert!(reason.contains("warning"));
        }
        TreeEvaluationOutcome::Available(_) => panic!("warning status must be rejected"),
    }
}

#[test]
fn rejects_stub_detector_results() {
    let before_stub = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "stub",
        0.25,
        12,
        10_000.0,
        12.0,
        "per_ha",
    );
    let after_ok = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.25,
        18,
        10_000.0,
        18.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before_stub], "img-a", &[after_ok]) {
        TreeEvaluationOutcome::Unavailable { reason } => {
            assert!(reason.to_lowercase().contains("stub"));
        }
        TreeEvaluationOutcome::Available(_) => panic!("stub detector must be rejected"),
    }
}

#[test]
fn handles_missing_before_or_after_plugin_data_without_fabricating_zero() {
    let after_only = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.3,
        64,
        10_000.0,
        64.0,
        "per_ha",
    );

    let missing_before = evaluate_session_pair_trees(
        "Site A",
        "img-b",
        &[],
        "img-a",
        std::slice::from_ref(&after_only),
    );
    assert!(matches!(
        missing_before,
        TreeEvaluationOutcome::Unavailable { .. }
    ));

    let missing_both = evaluate_session_pair_trees("Site A", "img-b", &[], "img-a", &[]);
    assert!(matches!(
        missing_both,
        TreeEvaluationOutcome::Unavailable { .. }
    ));
}

#[test]
fn rejects_mismatched_model_name() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11s-tree",
        0.35,
        80,
        10_000.0,
        80.0,
        "per_ha",
    );
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolov8m-tree",
        0.35,
        85,
        10_000.0,
        85.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Unavailable { reason } => {
            assert!(reason.contains("model_name") || reason.contains("yolo"));
        }
        TreeEvaluationOutcome::Available(_) => {
            panic!("mismatched model_name must fail fairness check")
        }
    }
}

#[test]
fn rejects_mismatched_confidence_threshold() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.25,
        80,
        10_000.0,
        80.0,
        "per_ha",
    );
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.55,
        65,
        10_000.0,
        65.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Unavailable { reason } => {
            assert!(reason.contains("confidence_threshold"));
        }
        TreeEvaluationOutcome::Available(_) => {
            panic!("mismatched confidence_threshold must fail fairness check")
        }
    }
}

#[test]
fn reports_density_comparison_when_analysis_area_differs() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        100,
        10_000.0,
        100.0,
        "per_ha",
    );
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        150,
        20_000.0,
        75.0,
        "per_ha",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Available(bundle) => {
            let density = bundle.density.expect("density comparison present");
            assert!(density.area_differs);
            assert_eq!(density.unit, "per_ha");
            assert!((density.before_density - 100.0).abs() < 1e-6);
            assert!((density.after_density - 75.0).abs() < 1e-6);
            assert!((density.density_delta - (-25.0)).abs() < 1e-6);
        }
        TreeEvaluationOutcome::Unavailable { reason } => panic!("unexpected unavailable: {reason}"),
    }
}

#[test]
fn normalizes_mixed_per_ha_and_per_m2_density_units() {
    let before = make_tree_run(
        "img-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        100,
        10_000.0,
        100.0,
        "per_ha",
    );
    // 0.025 trees/m2 == 250 trees/ha
    let after = make_tree_run(
        "img-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        250,
        10_000.0,
        0.025,
        "per_m2",
    );

    match evaluate_session_pair_trees("Site A", "img-b", &[before], "img-a", &[after]) {
        TreeEvaluationOutcome::Available(bundle) => {
            let density = bundle.density.expect("density comparison present");
            assert_eq!(density.unit, "per_ha");
            assert!((density.after_density - 250.0).abs() < 1e-6);
            assert!((density.density_delta - 150.0).abs() < 1e-6);
        }
        TreeEvaluationOutcome::Unavailable { reason } => panic!("unexpected unavailable: {reason}"),
    }
}

#[test]
fn multi_image_session_uses_only_representative_image_and_ignores_other_frames() {
    let rep_before = make_tree_run(
        "img-rep-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        40,
        10_000.0,
        40.0,
        "per_ha",
    );
    let extra_overlap_before = make_tree_run(
        "img-other-b",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        999,
        10_000.0,
        999.0,
        "per_ha",
    );
    let rep_after = make_tree_run(
        "img-rep-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        35,
        10_000.0,
        35.0,
        "per_ha",
    );
    let extra_overlap_after = make_tree_run(
        "img-other-a",
        TREE_DETECTION_PLUGIN_ID,
        "success",
        "yolo11-tree",
        0.35,
        888,
        10_000.0,
        888.0,
        "per_ha",
    );

    match evaluate_session_pair_trees(
        "Site A",
        "img-rep-b",
        &[extra_overlap_before, rep_before],
        "img-rep-a",
        &[extra_overlap_after, rep_after],
    ) {
        TreeEvaluationOutcome::Available(bundle) => {
            // Must be 35 - 40 = -5, never summed with 999 or 888
            assert_eq!(bundle.changes[0].before, 40);
            assert_eq!(bundle.changes[0].after, 35);
            assert_eq!(bundle.changes[0].change, -5);
        }
        TreeEvaluationOutcome::Unavailable { reason } => panic!("unexpected unavailable: {reason}"),
    }
}
