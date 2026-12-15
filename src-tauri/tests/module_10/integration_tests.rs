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
