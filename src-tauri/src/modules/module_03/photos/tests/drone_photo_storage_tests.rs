//! Pengujian unit Diesel ORM untuk layanan persistensi foto drone (`drone_photo_storage_io`).

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use crate::modules::module_03::orm_schema::{image, photo, project, session};
use crate::modules::module_03::photos::drone_photo_orm_struct::PhotoRow;
use crate::modules::module_03::photos::drone_photo_storage_io::get_photos_filtered;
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

fn insert_session(conn: &mut SqliteConnection, id: &str, project_id: &str, created_at: &str) {
    diesel::insert_into(session::table)
        .values((
            session::id.eq(id),
            session::project_id.eq(project_id),
            session::name.eq(id),
            session::created_at.eq(created_at),
            session::updated_at.eq(created_at),
        ))
        .execute(conn)
        .expect("insert session");
}

#[test]
fn test_get_photos_filtered_reads_standalone_photo_table() {
    let mut conn = open_in_memory_orm_db();

    let row = PhotoRow {
        id: "photo_001".to_string(),
        session_id: None,
        image_id: None,
        schema_version: 1,
        file_name: "DJI_0042.JPG".to_string(),
        latitude: -1.245,
        longitude: 116.845,
        altitude_agl: 85.5,
        heading_deg: 180.0,
        thumbnail_path: "/tmp/thumb_0042.jpg".to_string(),
        created_at: "2026-11-15T12:00:00Z".to_string(),
    };

    diesel::insert_into(photo::table)
        .values(&row)
        .execute(&mut conn)
        .expect("insert standalone photo");

    let list = get_photos_filtered(&mut conn, None, None, false).expect("get_photos_filtered");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].file_name, "DJI_0042.JPG");
    assert_eq!(list[0].file_path.as_deref(), Some("/tmp/thumb_0042.jpg"));
}

#[test]
fn test_get_photos_reads_module_01_image_source() {
    let mut conn = open_in_memory_orm_db();

    insert_project(&mut conn, "proj_1", "Project A");
    insert_session(&mut conn, "sess_1", "proj_1", "2026-11-29T00:00:00Z");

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
            image::analysis_ready.eq(Some(1)),
        ))
        .execute(&mut conn)
        .expect("insert module 1 image");

    let list = get_photos_filtered(&mut conn, None, None, false).expect("get_photos_filtered");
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
    assert!((list[0].latitude - (-1.250)).abs() < 1e-6);
    assert!((list[0].altitude_agl - 95.0).abs() < 1e-6);
    assert!((list[0].heading_deg - 45.0).abs() < 1e-6);
    // The footprint the map draws is aap_geo's, centred on the photo.
    let bounds = list[0].footprint_bounds.expect("footprint from altitude");
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    assert!((width_m - 2.0 * 95.0 * 30f64.to_radians().tan()).abs() < 1e-6);
    assert!((height_m / width_m - 0.75).abs() < 1e-9);
    assert!(bounds[0] < 116.85 && bounds[2] > 116.85);
}

#[test]
fn test_get_photos_filtered_skips_empty_newest_session() {
    let mut conn = open_in_memory_orm_db();

    insert_project(&mut conn, "proj_1", "Project A");
    insert_session(&mut conn, "sess_old", "proj_1", "2026-11-29T08:00:00Z");
    insert_session(
        &mut conn,
        "sess_new_empty",
        "proj_1",
        "2026-11-30T08:00:00Z",
    );

    diesel::insert_into(image::table)
        .values((
            image::id.eq("img_old_1"),
            image::session_id.eq("sess_old"),
            image::file_path.eq("/lib/projects/proj_1/sessions/sess_old/images/DJI_0001.JPG"),
            image::location_lat.eq(Some(-1.221)),
            image::location_lon.eq(Some(116.859)),
            image::captured_at.eq(Some("2026-11-29T08:05:00Z")),
            image::gps_altitude_m.eq(Some(80.0)),
            image::heading_deg.eq(Some(90.0)),
            image::analysis_ready.eq(Some(1)),
        ))
        .execute(&mut conn)
        .expect("insert image into older session");

    let list = get_photos_filtered(&mut conn, Some("proj_1"), None, true).expect("filtered");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "img_old_1");
    assert_eq!(list[0].session_id.as_deref(), Some("sess_old"));
}

#[test]
fn test_get_photos_filtered_isolates_by_project() {
    let mut conn = open_in_memory_orm_db();

    for (pid, sid, iid, path) in [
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
    ] {
        insert_project(&mut conn, pid, pid);
        insert_session(&mut conn, sid, pid, "2026-11-29T08:00:00Z");
        diesel::insert_into(image::table)
            .values((
                image::id.eq(iid),
                image::session_id.eq(sid),
                image::file_path.eq(path),
                image::location_lat.eq(Some(-1.22)),
                image::location_lon.eq(Some(116.86)),
                image::captured_at.eq(Some("2026-11-29T08:10:00Z")),
                image::gps_altitude_m.eq(Some(75.0)),
                image::heading_deg.eq(Some(10.0)),
                image::analysis_ready.eq(Some(1)),
            ))
            .execute(&mut conn)
            .expect("insert image");
    }

    let only_a = get_photos_filtered(&mut conn, Some("proj_a"), None, true).expect("proj_a");
    assert_eq!(only_a.len(), 1);
    assert_eq!(only_a[0].id, "img_a");

    let only_b = get_photos_filtered(&mut conn, Some("proj_b"), None, true).expect("proj_b");
    assert_eq!(only_b.len(), 1);
    assert_eq!(only_b[0].id, "img_b");

    let none = get_photos_filtered(&mut conn, Some("proj_missing"), None, true).expect("missing");
    assert!(none.is_empty());
}
