use aerial_analytics_platform_lib::modules::module_10::services::comparison_service::{
    compare_project_timeline_impl, compare_sessions_impl, get_change_summary_impl,
    get_observation_periods_impl, get_vegetation_change_impl,
};

use crate::common::fixtures::{
    create_test_env, insert_image, insert_project, insert_session, upsert_tree_detection_result,
    write_green_ratio_png,
};

#[test]
fn compares_before_after_sessions_persists_history_and_valid_zero_tree_count() {
    let env = create_test_env();
    let img_b = write_green_ratio_png(env.root.path(), "b.png", 10, 6);
    let img_a = write_green_ratio_png(env.root.path(), "a.png", 10, 3);

    let (proj, sess_b, sess_a) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "Kalimantan Plot");
        let sess_b = insert_session(&conn, proj, "Jan Baseline", "2026-01-10", "active");
        let sess_a = insert_session(&conn, proj, "Feb Followup", "2026-02-15", "active");
        let id_b = insert_image(
            &conn,
            sess_b,
            &img_b,
            Some("2026-01-10T09:00:00"),
            Some(-1.15),
            Some(116.86),
            Some(100.0),
            Some(true),
        );
        let id_a = insert_image(
            &conn,
            sess_a,
            &img_a,
            Some("2026-02-15T09:00:00"),
            Some(-1.1501),
            Some(116.8601),
            Some(100.0),
            Some(true),
        );
        upsert_tree_detection_result(
            &conn,
            id_b,
            sess_b,
            serde_json::json!(20),
            "success",
            "yolo11-tree",
            0.35,
            10_000.0,
            20.0,
            "per_ha",
        );
        // After image validly detects 0 trees -> must NOT be treated as missing
        upsert_tree_detection_result(
            &conn,
            id_a,
            sess_a,
            serde_json::json!(0),
            "success",
            "yolo11-tree",
            0.35,
            10_000.0,
            0.0,
            "per_ha",
        );
        (proj, sess_b, sess_a)
    };

    let result = compare_sessions_impl(&env.state, &env.store, sess_b, sess_a, Some(10.0))
        .expect("comparison");
    assert_eq!(result.interval_days, 36);
    assert!((result.change.change - (-30.0)).abs() < 1e-6);
    assert!(result.tree_count_available);
    assert_eq!(result.tree_count_changes[0].before, 20);
    assert_eq!(result.tree_count_changes[0].after, 0);
    assert_eq!(result.tree_count_changes[0].change, -20);
    assert_eq!(result.tree_count_changes[0].unit, "pohon");
    assert_eq!(result.temporal_change_result.tree_count_delta, -20);
    assert_eq!(
        result.module11_payload.vegetation_coverage.unit,
        "percentage_points"
    );

    let history = get_change_summary_impl(&env.state, proj).expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].metric, "vegetation_coverage_percent");
}

#[test]
fn ignores_warning_and_stub_m7_runs_in_full_session_comparison() {
    let env = create_test_env();
    let img_b = write_green_ratio_png(env.root.path(), "b.png", 10, 5);
    let img_a = write_green_ratio_png(env.root.path(), "a.png", 10, 7);

    let (sess_b, sess_a) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "Stub Test");
        let sess_b = insert_session(&conn, proj, "Before", "2026-01-01", "active");
        let sess_a = insert_session(&conn, proj, "After", "2026-02-01", "active");
        let id_b = insert_image(
            &conn,
            sess_b,
            &img_b,
            Some("2026-01-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        let id_a = insert_image(
            &conn,
            sess_a,
            &img_a,
            Some("2026-02-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        upsert_tree_detection_result(
            &conn,
            id_b,
            sess_b,
            serde_json::json!(15),
            "success",
            "stub",
            0.25,
            10_000.0,
            15.0,
            "per_ha",
        );
        upsert_tree_detection_result(
            &conn,
            id_a,
            sess_a,
            serde_json::json!(22),
            "success",
            "yolo11-tree",
            0.25,
            10_000.0,
            22.0,
            "per_ha",
        );
        (sess_b, sess_a)
    };

    let res =
        compare_sessions_impl(&env.state, &env.store, sess_b, sess_a, None).expect("comparison");
    assert!(!res.tree_count_available);
    assert!(res
        .tree_count_unavailable_reason
        .unwrap_or_default()
        .to_lowercase()
        .contains("stub"));
    assert!(res.tree_count_changes.is_empty());
}

#[test]
fn rejects_cross_project_same_session_or_non_chronological_sessions() {
    let env = create_test_env();
    let img_1 = write_green_ratio_png(env.root.path(), "1.png", 10, 5);
    let img_2 = write_green_ratio_png(env.root.path(), "2.png", 10, 6);
    let img_3 = write_green_ratio_png(env.root.path(), "3.png", 10, 6);

    let (p1_s1, p2_s1, p1_s2) = {
        let conn = env.state.db.lock().unwrap();
        let p1 = insert_project(&conn, "P1");
        let p2 = insert_project(&conn, "P2");
        let p1_s1 = insert_session(&conn, p1, "P1 Early", "2026-01-01", "active");
        let p1_s2 = insert_session(&conn, p1, "P1 Late", "2026-02-01", "active");
        let p2_s1 = insert_session(&conn, p2, "P2 Other", "2026-02-01", "active");
        insert_image(
            &conn,
            p1_s1,
            &img_1,
            Some("2026-01-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            p1_s2,
            &img_2,
            Some("2026-02-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            p2_s1,
            &img_3,
            Some("2026-02-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        (p1_s1, p2_s1, p1_s2)
    };

    let same_err = compare_sessions_impl(&env.state, &env.store, p1_s1, p1_s1, None).unwrap_err();
    assert_eq!(same_err.code, "TEMPORAL_ANALYSIS_ERROR");

    let cross_err = compare_sessions_impl(&env.state, &env.store, p1_s1, p2_s1, None).unwrap_err();
    assert_eq!(cross_err.code, "TEMPORAL_SESSION_MISMATCH");

    let reverse_err =
        compare_sessions_impl(&env.state, &env.store, p1_s2, p1_s1, None).unwrap_err();
    assert!(!reverse_err.code.is_empty());
}

#[test]
fn lists_observation_periods_intra_session_report_and_project_timeline() {
    let env = create_test_env();
    let img_1 = write_green_ratio_png(env.root.path(), "t1.png", 10, 8);
    let img_2 = write_green_ratio_png(env.root.path(), "t2.png", 10, 5);
    let img_3 = write_green_ratio_png(env.root.path(), "t3.png", 10, 2);

    let (proj, s_multi, _s3) = {
        let conn = env.state.db.lock().unwrap();
        let proj = insert_project(&conn, "Timeline");
        let s1 = insert_session(&conn, proj, "Multi", "2026-01-01", "active");
        insert_image(
            &conn,
            s1,
            &img_1,
            Some("2026-01-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        insert_image(
            &conn,
            s1,
            &img_2,
            Some("2026-01-15T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        let s3 = insert_session(&conn, proj, "March", "2026-03-01", "active");
        insert_image(
            &conn,
            s3,
            &img_3,
            Some("2026-03-01T08:00:00"),
            None,
            None,
            None,
            Some(true),
        );
        (proj, s1, s3)
    };

    let periods = get_observation_periods_impl(&env.store, s_multi).expect("periods");
    assert_eq!(periods.periods.len(), 2);

    let intra = get_vegetation_change_impl(&env.state, &env.store, s_multi).expect("intra report");
    assert_eq!(intra.interval_days, 14);
    assert!((intra.change.change - (-30.0)).abs() < 1e-6);

    let timeline =
        compare_project_timeline_impl(&env.state, &env.store, proj, Some(10.0)).expect("timeline");
    assert_eq!(timeline.len(), 1);
    assert_eq!(timeline[0].interval_days, 45);
    assert!(timeline[0].significant);
}
