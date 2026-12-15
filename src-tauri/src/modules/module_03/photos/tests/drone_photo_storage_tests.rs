//! Diesel ORM unit tests for the drone photo and session persistence service (`drone_photo_storage_io`).

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use crate::modules::module_03::orm_schema::{image, project, session};
use crate::modules::module_03::photos::drone_photo_storage_io::{
    get_photos_filtered, get_project_photo_sessions,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

fn insert_project(conn: &mut SqliteConnection, id: &str, name: &str) {
    diesel::insert_into(project::table)
        .values((
            project::id.eq(id),
            project::name.eq(name),
            project::created_at.eq("2026-11-29T00:00:00Z"),
            project::updated_at.eq("2026-11-29T00:00:00Z"),
        ))
        .execute(conn)
        .expect("insert project");
}

fn insert_session(
    conn: &mut SqliteConnection,
    id: &str,
    project_id: &str,
    status: &str,
    created_at: &str,
) {
    diesel::insert_into(session::table)
        .values((
            session::id.eq(id),
            session::project_id.eq(project_id),
            session::name.eq(id),
            session::status.eq(status),
            session::created_at.eq(created_at),
            session::updated_at.eq(created_at),
        ))
        .execute(conn)
        .expect("insert session");
}

fn insert_geotagged_image(
    conn: &mut SqliteConnection,
    id: &str,
    session_id: &str,
    path: &str,
    captured_at: &str,
) {
    diesel::insert_into(image::table)
        .values((
            image::id.eq(id),
            image::session_id.eq(session_id),
            image::file_path.eq(path),
            image::location_lat.eq(Some(-1.221)),
            image::location_lon.eq(Some(116.859)),
            image::captured_at.eq(Some(captured_at)),
            image::gps_altitude_m.eq(Some(80.0)),
            image::heading_deg.eq(Some(90.0)),
            image::analysis_ready.eq(Some(1)),
        ))
        .execute(conn)
        .expect("insert image");
}

#[test]
fn test_get_photos_reads_module_01_image_source() {
    let mut conn = open_in_memory_orm_db();

    insert_project(&mut conn, "proj_1", "Project A");
    insert_session(
        &mut conn,
        "sess_1",
        "proj_1",
        "active",
        "2026-11-29T00:00:00Z",
    );

    diesel::insert_into(image::table)
        .values((
            image::id.eq("img_m1_01"),
            image::session_id.eq("sess_1"),
            image::file_path.eq("/lib/projects/proj_1/sessions/sess_1/images/DJI_0100.JPG"),
            image::location_lat.eq(Some(-1.250)),
            image::location_lon.eq(Some(116.850)),
            image::captured_at.eq(Some("2026-11-29T08:00:00Z")),
            image::gps_altitude_m.eq(Some(95.0)),
            image::heading_deg.eq(Some(45.0)),
            image::file_size.eq(Some(2_048_000_i64)),
            image::width.eq(Some(4000_i64)),
            image::height.eq(Some(3000_i64)),
            image::gsd_source.eq(Some("gps_altitude_msl")),
            image::analysis_ready.eq(Some(1)),
        ))
        .execute(&mut conn)
        .expect("insert module 1 image");

    let list = get_photos_filtered(&mut conn, None, None, None, false, false).expect("get_photos");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "img_m1_01");
    assert_eq!(list[0].image_id.as_deref(), Some("img_m1_01"));
    assert_eq!(list[0].session_id.as_deref(), Some("sess_1"));
    assert_eq!(list[0].file_name, "DJI_0100.JPG");
    assert_eq!(
        list[0].file_path.as_deref(),
        Some("/lib/projects/proj_1/sessions/sess_1/images/DJI_0100.JPG")
    );
    assert_eq!(list[0].file_size, Some(2_048_000));
    assert_eq!(list[0].width, Some(4000));
    assert_eq!(list[0].height, Some(3000));
    assert_eq!(list[0].gsd_source.as_deref(), Some("gps_altitude_msl"));
    assert!((list[0].latitude - (-1.250)).abs() < 1e-6);
    assert!((list[0].altitude_agl - 95.0).abs() < 1e-6);
    assert!((list[0].heading_deg - 45.0).abs() < 1e-6);
    let bounds = list[0].footprint_bounds.expect("footprint from altitude");
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    assert!((width_m - 2.0 * 95.0 * 30f64.to_radians().tan()).abs() < 1e-6);
    assert!((height_m / width_m - 0.75).abs() < 1e-9);
    assert!(bounds[0] < 116.85 && bounds[2] > 116.85);
}

#[test]
fn test_get_photos_filtered_skips_empty_and_archived_newest_sessions() {
    let mut conn = open_in_memory_orm_db();

    insert_project(&mut conn, "proj_1", "Project A");
    insert_session(
        &mut conn,
        "sess_active_old",
        "proj_1",
        "active",
        "2026-11-29T08:00:00Z",
    );
    insert_session(
        &mut conn,
        "sess_active_empty",
        "proj_1",
        "active",
        "2026-11-30T08:00:00Z",
    );
    insert_session(
        &mut conn,
        "sess_archived_newest",
        "proj_1",
        "archived",
        "2026-12-01T08:00:00Z",
    );

    insert_geotagged_image(
        &mut conn,
        "img_old_1",
        "sess_active_old",
        "/lib/projects/proj_1/sessions/sess_active_old/images/DJI_0001.JPG",
        "2026-11-29T08:05:00Z",
    );
    insert_geotagged_image(
        &mut conn,
        "img_arch_1",
        "sess_archived_newest",
        "/lib/projects/proj_1/sessions/sess_archived_newest/images/DJI_0099.JPG",
        "2026-12-01T08:05:00Z",
    );

    // Default latest_populated_session_only must pick active session, never archived
    let latest = get_photos_filtered(&mut conn, Some("proj_1"), None, None, true, false)
        .expect("latest active");
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].id, "img_old_1");
    assert_eq!(latest[0].session_id.as_deref(), Some("sess_active_old"));

    // AllActive must exclude archived sessions
    let all_active = get_photos_filtered(&mut conn, Some("proj_1"), None, None, false, false)
        .expect("all active");
    assert_eq!(all_active.len(), 1);
    assert_eq!(all_active[0].id, "img_old_1");

    // Requesting archived session explicitly with include_archived=false returns empty
    let archived_blocked = get_photos_filtered(
        &mut conn,
        Some("proj_1"),
        Some("sess_archived_newest"),
        None,
        false,
        false,
    )
    .expect("archived blocked");
    assert!(archived_blocked.is_empty());

    // Summary lists only active sessions and tracks archived count
    let summary = get_project_photo_sessions(&mut conn, Some("proj_1")).expect("summary");
    assert_eq!(summary.archived_session_count, 1);
    assert_eq!(summary.active_sessions.len(), 2);
    assert_eq!(
        summary.default_session_id.as_deref(),
        Some("sess_active_old")
    );
}

#[test]
fn test_get_photos_filtered_isolates_by_project() {
    let mut conn = open_in_memory_orm_db();

    [
        (
            "proj_a",
            "sess_a",
            "img_a",
            "/lib/projects/proj_a/sessions/sess_a/images/A.JPG",
        ),
        (
            "proj_b",
            "sess_b",
            "img_b",
            "/lib/projects/proj_b/sessions/sess_b/images/B.JPG",
        ),
    ]
    .into_iter()
    .for_each(|(pid, sid, iid, path)| {
        insert_project(&mut conn, pid, pid);
        insert_session(&mut conn, sid, pid, "active", "2026-11-29T08:00:00Z");
        insert_geotagged_image(&mut conn, iid, sid, path, "2026-11-29T08:10:00Z");
    });

    let only_a =
        get_photos_filtered(&mut conn, Some("proj_a"), None, None, true, false).expect("proj_a");
    assert_eq!(only_a.len(), 1);
    assert_eq!(only_a[0].id, "img_a");

    let only_b =
        get_photos_filtered(&mut conn, Some("proj_b"), None, None, true, false).expect("proj_b");
    assert_eq!(only_b.len(), 1);
    assert_eq!(only_b[0].id, "img_b");

    // Cross-project session_id must not leak
    let cross = get_photos_filtered(
        &mut conn,
        Some("proj_b"),
        Some("sess_a"),
        None,
        false,
        false,
    )
    .expect("cross");
    assert!(cross.is_empty());

    let none = get_photos_filtered(&mut conn, Some("proj_missing"), None, None, true, false)
        .expect("missing");
    assert!(none.is_empty());
}
