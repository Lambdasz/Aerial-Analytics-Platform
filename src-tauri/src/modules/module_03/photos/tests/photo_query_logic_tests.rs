//! Pure unit tests (zero I/O) for `photo_query_logic`.

use crate::modules::module_03::photos::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::photos::photo_query_logic::{
    build_photo_query_spec, normalize_optional_id, select_default_session_id,
    sort_photos_deterministic, summarize_project_sessions, PhotoSessionScope, RawImageCountRecord,
    RawSessionRecord,
};

#[test]
fn test_normalize_optional_id_trims_and_drops_blank() {
    assert_eq!(normalize_optional_id(None), None);
    assert_eq!(normalize_optional_id(Some("   ")), None);
    assert_eq!(
        normalize_optional_id(Some("  proj_1  ")),
        Some("proj_1".to_string())
    );
}

#[test]
fn test_build_photo_query_spec_priority_and_dedupe() {
    // session_id wins over session_ids & latest flag
    let sids = vec!["s2".to_string(), "s3".to_string()];
    let spec = build_photo_query_spec(Some(" p1 "), Some(" s1 "), Some(&sids), true, false);
    assert_eq!(spec.project_id.as_deref(), Some("p1"));
    assert_eq!(spec.scope, PhotoSessionScope::Single("s1".to_string()));
    assert!(!spec.include_archived);

    // session_ids dedupes and ignores blanks
    let dupes = vec![
        " s2 ".to_string(),
        "   ".to_string(),
        "s3".to_string(),
        "s2".to_string(),
    ];
    let spec_multi = build_photo_query_spec(Some("p1"), None, Some(&dupes), true, false);
    assert_eq!(
        spec_multi.scope,
        PhotoSessionScope::Multiple(vec!["s2".to_string(), "s3".to_string()])
    );

    // latest flag when no explicit session
    let spec_latest = build_photo_query_spec(Some("p1"), None, None, true, false);
    assert_eq!(spec_latest.scope, PhotoSessionScope::LatestActivePopulated);

    // all active when latest flag is false
    let spec_all = build_photo_query_spec(Some("p1"), None, None, false, false);
    assert_eq!(spec_all.scope, PhotoSessionScope::AllActive);
}

#[test]
fn test_summarize_project_sessions_excludes_archived_and_picks_latest_geotagged() {
    let raw_sessions = vec![
        RawSessionRecord {
            id: "ses_old".to_string(),
            project_id: "proj_1".to_string(),
            name: "Sesi 1".to_string(),
            status: "active".to_string(),
            date_start: None,
            date_end: None,
            created_at: "2026-12-01T08:00:00Z".to_string(),
        },
        RawSessionRecord {
            id: "ses_new_empty".to_string(),
            project_id: "proj_1".to_string(),
            name: "Sesi 2 (Tanpa GPS)".to_string(),
            status: "active".to_string(),
            date_start: None,
            date_end: None,
            created_at: "2026-12-02T08:00:00Z".to_string(),
        },
        RawSessionRecord {
            id: "ses_newest_archived".to_string(),
            project_id: "proj_1".to_string(),
            name: "Sesi 3 (Archived)".to_string(),
            status: "archived".to_string(),
            date_start: None,
            date_end: None,
            created_at: "2026-12-03T08:00:00Z".to_string(),
        },
    ];

    let raw_images = vec![
        RawImageCountRecord {
            session_id: "ses_old".to_string(),
            has_gps: true,
            analysis_ready: true,
        },
        RawImageCountRecord {
            session_id: "ses_old".to_string(),
            has_gps: false,
            analysis_ready: true,
        },
        RawImageCountRecord {
            session_id: "ses_new_empty".to_string(),
            has_gps: false,
            analysis_ready: true,
        },
        RawImageCountRecord {
            session_id: "ses_newest_archived".to_string(),
            has_gps: true,
            analysis_ready: true,
        },
    ];

    let summary = summarize_project_sessions(Some("proj_1".to_string()), raw_sessions, &raw_images);
    assert_eq!(summary.archived_session_count, 1);
    assert_eq!(summary.active_sessions.len(), 2);
    // Newest active first
    assert_eq!(summary.active_sessions[0].session_id, "ses_new_empty");
    assert_eq!(summary.active_sessions[0].total_photo_count, 1);
    assert_eq!(summary.active_sessions[0].geotagged_photo_count, 0);
    assert_eq!(summary.active_sessions[1].session_id, "ses_old");
    assert_eq!(summary.active_sessions[1].total_photo_count, 2);
    assert_eq!(summary.active_sessions[1].geotagged_photo_count, 1);
    // Default skips both archived and empty active sessions
    assert_eq!(summary.default_session_id.as_deref(), Some("ses_old"));
    assert_eq!(
        select_default_session_id(&summary.active_sessions).as_deref(),
        Some("ses_old")
    );
}

#[test]
fn test_sort_photos_deterministic_orders_by_created_at_then_id_desc() {
    let make = |id: &str, ts: &str| PhotoMetadata {
        id: id.to_string(),
        session_id: Some("s1".to_string()),
        image_id: Some(id.to_string()),
        schema_version: 1,
        file_name: format!("{id}.JPG"),
        latitude: -1.2,
        longitude: 116.8,
        altitude_agl: 50.0,
        heading_deg: 0.0,
        thumbnail_path: String::new(),
        file_path: None,
        file_size: None,
        width: None,
        height: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
        created_at: ts.to_string(),
    };

    let sorted = sort_photos_deterministic(vec![
        make("a", "2026-12-01T10:00:00Z"),
        make("b", "2026-12-01T10:00:00Z"),
        make("c", "2026-12-02T10:00:00Z"),
    ]);
    let ids: Vec<&str> = sorted.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["c", "b", "a"]);
}
