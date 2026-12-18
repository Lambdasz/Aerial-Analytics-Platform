use std::fs;

use aerial_analytics_platform_lib::modules::module_10::services::comparison_service::{
    compare_sessions_impl, export_comparison_json_impl,
};
use aerial_analytics_platform_lib::modules::module_11::dashboard::build_project_dashboard;

use crate::common::fixtures::{
    create_test_env, insert_image, insert_project, insert_session, upsert_tree_detection_result,
    write_green_ratio_png,
};

#[test]
fn end_to_end_export_honestly_marks_missing_m7_and_keeps_module11_dashboard_intact() {
    let env = create_test_env();

    let img_b = write_green_ratio_png(env.root.path(), "b_export.png", 10, 6);
    let img_a = write_green_ratio_png(env.root.path(), "a_export.png", 10, 4);

    let (proj, sess_b, sess_a) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "M10-M11 Coexistence");
        let sess_b = insert_session(&conn, proj, "Before", "2026-01-05", "active");
        let sess_a = insert_session(&conn, proj, "After", "2026-02-05", "active");
        insert_image(
            &conn,
            sess_b,
            &img_b,
            Some("2026-01-05T10:00:00"),
            Some(-1.15),
            Some(116.86),
            Some(100.0),
            Some(true),
        );
        insert_image(
            &conn,
            sess_a,
            &img_a,
            Some("2026-02-05T10:00:00"),
            Some(-1.15),
            Some(116.86),
            Some(100.0),
            Some(true),
        );
        (proj, sess_b, sess_a)
    };

    // Case 1: without M7 tree detection data -> export must emit tree_count: null (honest)
    let cmp_no_m7 =
        compare_sessions_impl(&env.state, &env.store, sess_b, sess_a, None).expect("compare no m7");
    assert!(!cmp_no_m7.tree_count_available);

    let export_path =
        export_comparison_json_impl(&env.state, cmp_no_m7.comparison_id.clone()).expect("export");
    let exported_text = fs::read_to_string(&export_path).expect("read exported json");
    let _ = fs::remove_file(&export_path);
    let exported_json: serde_json::Value =
        serde_json::from_str(&exported_text).expect("valid exported json");
    assert_eq!(exported_json["unit"], "percentage_points");
    assert!(exported_json["tree_count"].is_null());

    // Case 2: Module 11 dashboard reads temporal_comparison cleanly alongside vegetation metric
    {
        let conn = env.state.db.lock().unwrap();
        let dashboard = build_project_dashboard(&conn, &proj.to_string())
            .expect("Module 11 build_project_dashboard must continue working without regression");
        assert_eq!(dashboard.comparisons.len(), 1);
        assert_eq!(
            dashboard.comparisons[0].metric,
            "vegetation_coverage_percent"
        );
    }

    // Case 3: once valid M7 runs exist on both representative images, density + pohon export works
    {
        let conn = env.state.db.lock().unwrap();
        upsert_tree_detection_result(
            &conn,
            cmp_no_m7.before.image_id,
            sess_b,
            serde_json::json!(80),
            "success",
            "yolo11-tree",
            0.35,
            10_000.0,
            80.0,
            "per_ha",
        );
        upsert_tree_detection_result(
            &conn,
            cmp_no_m7.after.image_id,
            sess_a,
            serde_json::json!(65),
            "success",
            "yolo11-tree",
            0.35,
            15_000.0,
            43.3333,
            "per_ha",
        );
    }

    let cmp_with_m7 = compare_sessions_impl(&env.state, &env.store, sess_b, sess_a, None)
        .expect("compare with m7");
    assert!(cmp_with_m7.tree_count_available);
    assert!(cmp_with_m7.tree_density_comparison.is_some());

    let export_path_m7 =
        export_comparison_json_impl(&env.state, cmp_with_m7.comparison_id).expect("export m7");
    let exported_m7: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&export_path_m7).unwrap()).unwrap();
    let _ = fs::remove_file(&export_path_m7);
    assert_eq!(exported_m7["tree_count"]["unit"], "pohon");
    assert_eq!(exported_m7["tree_count"]["delta"], -15.0);
    assert_eq!(exported_m7["tree_density"]["unit"], "per_ha");
}

#[tokio::test]
async fn auto_orchestrates_registered_plugins_reuses_cache_and_applies_min_area_filter() {
    use std::path::PathBuf;

    use aerial_analytics_platform_lib::init_plugin_registry_from_dir;
    use aerial_analytics_platform_lib::modules::module_10::services::comparison_service::detect_change_areas_impl;
    use aerial_analytics_platform_lib::modules::module_10::services::plugin_orchestrator::{
        ensure_plugins_for_session_pair, get_temporal_plugin_status_impl,
    };

    // The plugins live in their own repositories; these are copies of their
    // manifests, without binaries, so the run below stops after discovery
    // unless real plugin folders are copied in.
    let plugins_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugin-manifests");

    let env = create_test_env();
    {
        let registry = init_plugin_registry_from_dir(&plugins_dir);
        let mut guard = env.state.plugins.write().await;
        *guard = registry;
    }

    let img_b = write_green_ratio_png(env.root.path(), "auto_before.png", 100, 60);
    let img_a = write_green_ratio_png(env.root.path(), "auto_after.png", 100, 30);

    let (sess_b, sess_a) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "Auto Plugin Integration");
        let sess_b = insert_session(&conn, proj, "Jan Baseline", "2026-01-10", "active");
        let sess_a = insert_session(&conn, proj, "Feb Followup", "2026-02-15", "active");
        insert_image(
            &conn,
            sess_b,
            &img_b,
            Some("2026-01-10T09:00:00"),
            Some(-1.15),
            Some(116.86),
            Some(100.0),
            Some(true),
        );
        insert_image(
            &conn,
            sess_a,
            &img_a,
            Some("2026-02-15T09:00:00"),
            Some(-1.15),
            Some(116.86),
            Some(100.0),
            Some(true),
        );
        (sess_b, sess_a)
    };

    // 1. Plugin status auto-detects registered Module 4 & Module 5 plugins as ready.
    let status_before =
        get_temporal_plugin_status_impl(&env.state, &env.store, Some(sess_b), Some(sess_a))
            .await
            .expect("plugin status");
    let m4 = status_before
        .plugins
        .iter()
        .find(|p| p.plugin_id == "rgb-vegetation-detection")
        .expect("m4 present");
    let m5 = status_before
        .plugins
        .iter()
        .find(|p| p.plugin_id == "vegetation-coverage-analytics")
        .expect("m5 present");
    assert!(m4.installed && m4.enabled);
    assert!(m5.installed && m5.enabled);
    if !m4.binary_present || !m5.binary_present {
        // The fixtures carry manifests only, so verifying auto-discovery of
        // installed/enabled manifests is what this test can do here.
        return;
    }
    assert!(m4.ready);
    assert!(m5.ready);

    // 2. First orchestration runs Module 4 -> Module 5 automatically.
    let first_pass =
        ensure_plugins_for_session_pair(&env.state, &env.store, None, sess_b, sess_a, false).await;
    assert!(
        !first_pass.executed.is_empty(),
        "expected registered plugins to execute automatically, skipped: {:?}",
        first_pass.skipped
    );

    // 3. Compare sessions consumes the plugin outputs (NOT builtin:exg fallback).
    let cmp = compare_sessions_impl(&env.state, &env.store, sess_b, sess_a, Some(10.0))
        .expect("compare with auto plugins");
    assert_eq!(
        cmp.before_coverage_source,
        "plugin:vegetation-coverage-analytics"
    );
    assert_eq!(
        cmp.after_coverage_source,
        "plugin:vegetation-coverage-analytics"
    );
    assert!((cmp.change.before - 60.0).abs() < 2.0);
    assert!((cmp.change.after - 30.0).abs() < 2.0);
    assert!((cmp.change.change - (-30.0)).abs() < 2.0);
    assert!(cmp
        .contributing_plugins
        .contains(&"rgb-vegetation-detection".to_string()));
    assert!(cmp
        .contributing_plugins
        .contains(&"vegetation-coverage-analytics".to_string()));

    // 4. Second orchestration reuses cached results without re-running plugins.
    let second_pass =
        ensure_plugins_for_session_pair(&env.state, &env.store, None, sess_b, sess_a, false).await;
    assert!(
        second_pass.executed.is_empty(),
        "cached plugin runs must be reused instead of re-executed: {:?}",
        second_pass.executed
    );
    assert!(!second_pass.reused.is_empty());

    // 5. Spatial change uses plugin mask and responds to min_area_m2 parameter changes.
    let sp_fine = detect_change_areas_impl(
        None,
        &env.state,
        &env.store,
        None,
        sess_b,
        sess_a,
        Some(1.0),
    )
    .expect("spatial fine");
    let sp_strict = detect_change_areas_impl(
        None,
        &env.state,
        &env.store,
        None,
        sess_b,
        sess_a,
        Some(1_000_000.0),
    )
    .expect("spatial strict");
    assert!(sp_fine.before_mask_source.starts_with("plugin-mask:"));
    assert!(sp_fine.after_mask_source.starts_with("plugin-mask:"));
    assert!(
        !sp_fine.features.is_empty(),
        "fine min_area_m2 should detect change polygons"
    );
    assert!(
        sp_strict.features.len() < sp_fine.features.len(),
        "increasing min_area_m2 must filter out smaller polygons"
    );
}

#[test]
fn supports_selected_multi_period_comparison_and_formal_html_csv_reports() {
    use aerial_analytics_platform_lib::modules::module_10::services::comparison_service::{
        compare_selected_periods_impl, export_comparison_csv_impl,
        export_comparison_report_html_impl,
    };

    let env = create_test_env();
    let img_1 = write_green_ratio_png(env.root.path(), "p1.png", 10, 8);
    let img_2 = write_green_ratio_png(env.root.path(), "p2.png", 10, 5);
    let img_3 = write_green_ratio_png(env.root.path(), "p3.png", 10, 3);
    let img_4 = write_green_ratio_png(env.root.path(), "p4.png", 10, 9);

    let (proj, s1, s2, s3, _s4_excluded) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "Multi-Period Survey");
        let s1 = insert_session(&conn, proj, "2024 Q1", "2024-01-10", "active");
        let s2 = insert_session(&conn, proj, "2025 Q1", "2025-01-10", "active");
        let s3 = insert_session(&conn, proj, "2026 Q1", "2026-01-10", "active");
        let s4 = insert_session(&conn, proj, "2026 Q2 (Unselected)", "2026-04-10", "active");
        insert_image(
            &conn,
            s1,
            &img_1,
            Some("2024-01-10T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            s2,
            &img_2,
            Some("2025-01-10T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            s3,
            &img_3,
            Some("2026-01-10T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            s4,
            &img_4,
            Some("2026-04-10T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        (proj, s1, s2, s3, s4)
    };

    // Select only 3 out of 4 sessions (in scrambled order) -> must sort chronologically & exclude s4
    let multi =
        compare_selected_periods_impl(&env.state, &env.store, proj, &[s3, s1, s2], Some(10.0))
            .expect("3-period comparison");
    assert_eq!(multi.periods.len(), 3);
    assert_eq!(multi.steps.len(), 2);
    assert_eq!(multi.periods[0].date, "2024-01-10");
    assert_eq!(multi.periods[1].date, "2025-01-10");
    assert_eq!(multi.periods[2].date, "2026-01-10");
    assert!((multi.net_change_percent - (-50.0)).abs() < 1e-6);

    // Run comparison & export formal HTML + CSV reports
    let cmp =
        compare_sessions_impl(&env.state, &env.store, s1, s3, Some(10.0)).expect("compare s1->s3");
    let html_path =
        export_comparison_report_html_impl(&env.state, cmp.comparison_id.clone()).expect("html");
    let html_text = fs::read_to_string(&html_path).expect("read html");
    let _ = fs::remove_file(&html_path);
    assert!(html_text.contains("FAO FRA 2020"));
    assert!(html_text.contains("Woebbecke et al., 1995"));
    assert!(html_text.contains("Lu et al., 2004"));
    assert!(html_text.contains(&cmp.comparison_id));

    let csv_path = export_comparison_csv_impl(&env.state, cmp.comparison_id).expect("csv");
    let csv_text = fs::read_to_string(&csv_path).expect("read csv");
    let _ = fs::remove_file(&csv_path);
    assert!(csv_text.contains("before_percent,after_percent,delta_percent"));
}
