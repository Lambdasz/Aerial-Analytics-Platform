use rusqlite::{params, Connection};

use super::*;
use crate::models::image::ImageFormat;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::orm::migrations::{image_table_columns_ddl, IMAGE_SCHEMA};
use crate::modules::module_01::orm::SessionStore;
use crate::modules::module_01::test_support::seed_image;

const IMAGE_CONTENT_HASH_INDEX: &str = "idx_image_content_hash";

struct TestDb {
    _dir: tempfile::TempDir,
    conn: Connection,
    store: SessionStore,
}

fn raw_db() -> TestDb {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("flight_session.db");
    let conn = Connection::open(&path).expect("open sqlite db");
    let store = SessionStore::new(path);
    TestDb {
        _dir: dir,
        conn,
        store,
    }
}

fn migrated_db() -> TestDb {
    let env = raw_db();
    env.store.run_migrations().expect("init schema");
    env
}

fn test_project(store: &SessionStore) -> Project {
    store
        .create_project("Test Project".to_string(), None)
        .expect("create test project")
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        params![table],
        |row| row.get::<_, i64>(0),
    )
    .expect("table_exists")
        != 0
}

fn table_columns(conn: &Connection, table: &str) -> Vec<String> {
    conn.prepare(&format!("PRAGMA table_info({table})"))
        .expect("table_info")
        .query_map([], |row| row.get::<_, String>(1))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("column names")
}

/// Minimal image row for insert tests; `content_hash` is what matters.
fn image_row(session_id: Uuid, file_path: &str, content_hash: Option<&str>) -> Image {
    Image {
        id: Uuid::new_v4(),
        session_id,
        file_path: file_path.to_string(),
        location_lat: None,
        location_lon: None,
        captured_at: None,
        gps_altitude_m: None,
        width: None,
        height: None,
        format: Some("jpeg".to_string()),
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: content_hash.map(str::to_string),
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: Some(true),
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
    }
}

fn img(captured_at: &str) -> Image {
    Image {
        id: Uuid::new_v4(),
        session_id: Uuid::new_v4(),
        file_path: "test.jpg".to_string(),
        location_lat: Some(0.0),
        location_lon: Some(0.0),
        captured_at: Some(captured_at.parse().unwrap()),
        gps_altitude_m: None,
        width: None,
        height: None,
        format: None,
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: None,
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
    }
}

#[test]
fn compute_date_range_empty_is_none() {
    assert_eq!(compute_date_range(&[]), None);
}

#[test]
fn compute_date_range_picks_min_and_max() {
    let images = vec![
        img("2026-09-20T10:00:00"),
        img("2026-09-18T07:15:00"),
        img("2026-09-25T09:40:00"),
    ];
    let (start, end) = compute_date_range(&images).unwrap();
    assert_eq!(
        start,
        "2026-09-18T07:15:00".parse::<NaiveDateTime>().unwrap()
    );
    assert_eq!(end, "2026-09-25T09:40:00".parse::<NaiveDateTime>().unwrap());
}

#[test]
fn default_session_name_formats_timestamp() {
    let at: NaiveDateTime = "2026-09-18T07:12:00".parse().unwrap();
    assert_eq!(default_session_name(at), "Session - 2026-09-18 07:12");
}

fn full_metadata() -> ImageMetadata {
    ImageMetadata {
        gps_latitude: Some(-7.5),
        gps_longitude: Some(110.0),
        gps_altitude_m: Some(120.0),
        date_time_original: "2026-09-18T07:12:00".parse().ok(),
        width: Some(4000),
        height: Some(3000),
        format: Some(ImageFormat::Jpeg),
        make: Some("DJI".to_string()),
        camera_model_name: Some("Mavic 3".to_string()),
        ..ImageMetadata::default()
    }
}

fn migrated_setup() -> TestDb {
    migrated_db()
}

#[test]
fn image_from_metadata_maps_all_fields() {
    let image_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    let image = image_from_metadata(
        image_id,
        session_id,
        "/photos/a.jpg".to_string(),
        &full_metadata(),
    );
    assert_eq!(image.id, image_id);
    assert_eq!(image.session_id, session_id);
    assert_eq!(image.location_lat, Some(-7.5));
    assert_eq!(image.location_lon, Some(110.0));
    assert_eq!(
        image.captured_at,
        Some("2026-09-18T07:12:00".parse::<NaiveDateTime>().unwrap())
    );
    assert_eq!(image.gps_altitude_m, Some(120.0));
    assert_eq!(image.width, Some(4000));
    assert_eq!(image.height, Some(3000));
    assert_eq!(image.format.as_deref(), Some("jpeg"));
    assert_eq!(image.make.as_deref(), Some("DJI"));
    assert_eq!(image.camera_model.as_deref(), Some("Mavic 3"));
}

#[test]
fn image_from_metadata_empty_is_all_none() {
    let image = image_from_metadata(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "/photos/b.dng".to_string(),
        &ImageMetadata::default(),
    );
    assert_eq!(image.location_lat, None);
    assert_eq!(image.captured_at, None);
    assert_eq!(image.width, None);
    assert_eq!(image.format, None);
}

#[test]
fn insert_and_get_image_round_trip() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");
    let image = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/photos/a.jpg".to_string(),
        &full_metadata(),
    );
    env.store.insert_image(&image).expect("insert");
    assert_eq!(env.store.get_image(image.id).expect("get"), image);
    let listed = env.store.get_images_by_session(session.id).expect("list");
    assert_eq!(listed, vec![image]);
}

/// Builds a session holding one mild outlier (above the hard floor, but
/// a clear relative outlier against a tight sharp cluster) plus five
/// sharp images, inserted in the given order, then reclassifies it.
/// Returns the outlier's `is_blurry` after reclassification.
fn reclassified_outlier_flag(
    store: &SessionStore,
    project_id: Uuid,
    outlier_first: bool,
) -> Option<bool> {
    let session = store.create_session(project_id, None).expect("session");
    let suffix = if outlier_first { "a" } else { "b" };
    let mut outlier = image_row(
        session.id,
        &format!("/photos/{suffix}/outlier.jpg"),
        Some(&format!("outlier-{suffix}")),
    );
    outlier.blur_score = Some(30.0);
    let sharp_scores = [95.0, 100.0, 105.0, 98.0, 102.0];
    let sharp: Vec<Image> = sharp_scores
        .iter()
        .enumerate()
        .map(|(n, score)| {
            let mut image = image_row(
                session.id,
                &format!("/photos/{suffix}/sharp{n}.jpg"),
                Some(&format!("sharp-{suffix}-{n}")),
            );
            image.blur_score = Some(*score);
            image
        })
        .collect();

    if outlier_first {
        store.insert_image(&outlier).expect("insert outlier");
        for image in &sharp {
            store.insert_image(image).expect("insert sharp");
        }
    } else {
        for image in &sharp {
            store.insert_image(image).expect("insert sharp");
        }
        store.insert_image(&outlier).expect("insert outlier");
    }

    store
        .reclassify_session_blur(
            session.id,
            crate::modules::module_01::blur_detection::classify_with_stats,
        )
        .expect("reclassify");
    store.get_image(outlier.id).expect("get outlier").is_blurry
}

#[test]
fn reclassify_session_blur_does_not_depend_on_insert_order() {
    let env = migrated_setup();
    let project = test_project(&env.store);

    let outlier_imported_first = reclassified_outlier_flag(&env.store, project.id, true);
    let outlier_imported_last = reclassified_outlier_flag(&env.store, project.id, false);

    assert_eq!(
        outlier_imported_first, outlier_imported_last,
        "the same final score set must classify the same way regardless \
         of the order rows were inserted in"
    );
    assert_eq!(
        outlier_imported_first,
        Some(true),
        "a clear relative outlier against a tight sharp cluster should be flagged blurry"
    );
}

#[test]
fn reclassify_session_blur_mirrors_a_dng_from_its_jpeg() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg", Some("pair-jpg"));
    jpeg.blur_score = Some(30.0);
    jpeg.raw_sibling_id = Some(dng_id);
    let jpeg_id = jpeg.id;

    let mut dng = image_row(session.id, "/photos/pair.dng", Some("pair-dng"));
    dng.id = dng_id;
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    // A DNG's preview can score differently from its JPEG sibling — the
    // reclassification pass must still mirror the JPEG's flag rather
    // than treating this as an independent sample.
    dng.blur_score = Some(999.0);

    let sharp_scores = [95.0, 100.0, 105.0, 98.0, 102.0];
    for (n, score) in sharp_scores.iter().enumerate() {
        let mut image = image_row(
            session.id,
            &format!("/photos/sharp{n}.jpg"),
            Some(&format!("sharp{n}")),
        );
        image.blur_score = Some(*score);
        env.store.insert_image(&image).expect("insert sharp");
    }
    env.store.insert_image(&jpeg).expect("insert jpeg");
    env.store.insert_image(&dng).expect("insert dng");

    env.store
        .reclassify_session_blur(
            session.id,
            crate::modules::module_01::blur_detection::classify_with_stats,
        )
        .expect("reclassify");

    let jpeg_flag = env.store.get_image(jpeg_id).expect("get jpeg").is_blurry;
    let dng_flag = env.store.get_image(dng_id).expect("get dng").is_blurry;
    assert_eq!(
        jpeg_flag,
        Some(true),
        "the jpeg is a clear relative outlier"
    );
    assert_eq!(
        dng_flag, jpeg_flag,
        "the paired dng must mirror its jpeg's flag, not its own score"
    );
}

#[test]
fn reclassify_session_blur_excludes_a_standalone_dng_from_the_baseline() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let sharp_scores = [95.0, 100.0, 105.0, 98.0, 102.0];
    let sharp_ids: Vec<Uuid> = sharp_scores
        .iter()
        .enumerate()
        .map(|(n, score)| {
            let mut image = image_row(
                session.id,
                &format!("/photos/sharp{n}.jpg"),
                Some(&format!("sharp{n}")),
            );
            image.blur_score = Some(*score);
            let id = image.id;
            env.store.insert_image(&image).expect("insert sharp");
            id
        })
        .collect();

    // No jpeg sibling — scored from a DNG preview, which sits on a
    // different scale than a camera jpeg's, so it must not skew (or be
    // judged against) the jpeg baseline.
    let mut standalone_dng = image_row(session.id, "/photos/lone.dng", Some("lone-dng"));
    standalone_dng.format = Some("dng".to_string());
    standalone_dng.blur_score = Some(999.0);
    let dng_id = standalone_dng.id;
    env.store
        .insert_image(&standalone_dng)
        .expect("insert standalone dng");

    env.store
        .reclassify_session_blur(
            session.id,
            crate::modules::module_01::blur_detection::classify_with_stats,
        )
        .expect("reclassify");

    let dng_flag = env.store.get_image(dng_id).expect("get dng").is_blurry;
    assert_eq!(
        dng_flag, None,
        "a standalone dng has no jpeg to mirror and must stay unflagged"
    );

    for sharp_id in sharp_ids {
        let sharp = env.store.get_image(sharp_id).expect("get sharp");
        assert_eq!(
            sharp.is_blurry,
            Some(false),
            "a tight sharp cluster must not be skewed by the dng's outlying score"
        );
    }
}

#[test]
fn reclassify_session_blur_keeps_a_null_format_row_in_the_baseline() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let sharp_scores = [95.0, 100.0, 105.0, 98.0, 102.0];
    for (n, score) in sharp_scores.iter().enumerate() {
        let mut image = image_row(
            session.id,
            &format!("/photos/sharp{n}.jpg"),
            Some(&format!("sharp{n}")),
        );
        image.blur_score = Some(*score);
        env.store.insert_image(&image).expect("insert sharp");
    }

    // A row with no recorded format (e.g. migrated before the column
    // existed) scored inside the sharp cluster: it must still be kept in
    // the baseline, not silently dropped by NULL != 'dng' evaluating to
    // NULL.
    let mut null_format_sharp = image_row(session.id, "/photos/legacy-sharp.jpg", None);
    null_format_sharp.format = None;
    null_format_sharp.blur_score = Some(101.0);
    let sharp_id = null_format_sharp.id;
    env.store
        .insert_image(&null_format_sharp)
        .expect("insert null-format sharp");

    // And a null-format row that actually is a relative outlier, to
    // prove it is classified, not merely passed through untouched.
    let mut null_format_outlier = image_row(session.id, "/photos/legacy-outlier.jpg", None);
    null_format_outlier.format = None;
    null_format_outlier.blur_score = Some(30.0);
    let outlier_id = null_format_outlier.id;
    env.store
        .insert_image(&null_format_outlier)
        .expect("insert null-format outlier");

    env.store
        .reclassify_session_blur(
            session.id,
            crate::modules::module_01::blur_detection::classify_with_stats,
        )
        .expect("reclassify");

    assert_eq!(
        env.store.get_image(sharp_id).expect("get sharp").is_blurry,
        Some(false),
        "a null-format row inside the sharp cluster must not be dropped from the baseline"
    );
    assert_eq!(
        env.store
            .get_image(outlier_id)
            .expect("get outlier")
            .is_blurry,
        Some(true),
        "a null-format row must actively participate in classification, not just pass through"
    );
}

#[test]
fn reclassify_session_blur_clears_a_stale_flag_on_a_standalone_dng() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    // Simulates a row from before standalone DNGs were excluded (or one
    // that just lost its jpeg partner via unlink_sibling): it already
    // carries a score and a flag from an earlier, independent scoring
    // pass.
    let mut stale_dng = image_row(session.id, "/photos/stale.dng", Some("stale-dng"));
    stale_dng.format = Some("dng".to_string());
    stale_dng.blur_score = Some(5.0);
    stale_dng.is_blurry = Some(true);
    let dng_id = stale_dng.id;
    env.store
        .insert_image(&stale_dng)
        .expect("insert stale dng");

    env.store
        .reclassify_session_blur(
            session.id,
            crate::modules::module_01::blur_detection::classify_with_stats,
        )
        .expect("reclassify");

    assert_eq!(
        env.store.get_image(dng_id).expect("get dng").is_blurry,
        None,
        "a standalone dng's stale flag must be cleared, not left as-is"
    );
}

#[test]
fn incomplete_image_persists_with_nulls() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");
    let image = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/photos/b.jpg".to_string(),
        &ImageMetadata::default(),
    );
    env.store.insert_image(&image).expect("insert incomplete");
    let stored = env.store.get_image(image.id).expect("get");
    assert_eq!(stored.captured_at, None);
    assert_eq!(stored.location_lat, None);

    let missing = env.store.get_image(Uuid::new_v4());
    assert!(matches!(missing, Err(SessionError::ImageNotFound { .. })));
}

#[test]
fn migrate_upgrades_required_metadata_table_preserving_rows() {
    let env = raw_db();
    env.conn
        .execute(
            "CREATE TABLE session (
                id          TEXT PRIMARY KEY,
                project_id  TEXT NOT NULL,
                name        TEXT NOT NULL,
                date_start  TEXT,
                date_end    TEXT,
                status      TEXT NOT NULL DEFAULT 'active',
                created_at  TEXT NOT NULL,
                updated_at  TEXT NOT NULL
            )",
            [],
        )
        .expect("old session table");
    env.conn
        .execute(
            "CREATE TABLE image (
                id            TEXT PRIMARY KEY,
                session_id    TEXT NOT NULL REFERENCES session(id),
                file_path     TEXT NOT NULL UNIQUE,
                location_lat  REAL NOT NULL,
                location_lon  REAL NOT NULL,
                captured_at   TEXT NOT NULL
            )",
            [],
        )
        .expect("old image table");
    let session_id = Uuid::new_v4().to_string();
    env.conn
        .execute(
            "INSERT INTO session (id, project_id, name, date_start, date_end, status, created_at, updated_at)
             VALUES (?1, ?2, 'S', '2026-09-18 07:12:00', '2026-09-18 07:12:00', 'active', '2026-09-18T07:12:00+00:00', '2026-09-18T07:12:00+00:00')",
            params![session_id, Uuid::new_v4().to_string()],
        )
        .expect("old session row");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at)
             VALUES (?1, ?2, '/photos/old.jpg', -7.5, 110.0, '2026-09-18 07:12:00')",
            params![Uuid::new_v4().to_string(), session_id],
        )
        .expect("old image row");

    env.store.run_migrations().expect("migrate");

    // The rebuilt table gets the duplicate-detection index back.
    let index_count: i64 = env
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
            params![IMAGE_CONTENT_HASH_INDEX],
            |row| row.get(0),
        )
        .expect("index lookup");
    assert_eq!(index_count, 1);

    let old = env
        .store
        .find_image_by_path("/photos/old.jpg")
        .expect("old query")
        .expect("old row readable");
    assert_eq!(old.location_lat, Some(-7.5));
    assert_eq!(old.width, None);
    // Copy-on-import provenance is unknown for a migrated row: it keeps
    // pointing at the original path and is not rewritten.
    assert_eq!(old.file_path, "/photos/old.jpg");
    assert_eq!(old.source_path, None);
    assert_eq!(old.content_hash, None);
    assert_eq!(old.file_size, None);
    assert_eq!(old.raw_sibling_id, None);
    assert_eq!(old.analysis_ready, None);
    assert_eq!(old.blur_score, None);
    assert_eq!(old.is_blurry, None);

    // Previously impossible on the old schema: persisting an image
    // without GPS or capture time.
    let session_uuid = Uuid::parse_str(&session_id).expect("session uuid");
    let incomplete = image_from_metadata(
        Uuid::new_v4(),
        session_uuid,
        "/photos/new.jpg".to_string(),
        &ImageMetadata::default(),
    );
    env.store
        .insert_image(&incomplete)
        .expect("insert after migrate");

    // Second run is a no-op.
    env.store.run_migrations().expect("idempotent");
    assert_eq!(
        env.store
            .get_images_by_session(session_uuid)
            .expect("list")
            .len(),
        2
    );
}

#[test]
fn migrate_adds_blur_columns_to_an_existing_table_preserving_rows() {
    let env = raw_db();
    env.conn
        .execute(
            "CREATE TABLE session (
                id          TEXT PRIMARY KEY,
                project_id  TEXT NOT NULL,
                name        TEXT NOT NULL,
                date_start  TEXT,
                date_end    TEXT,
                status      TEXT NOT NULL DEFAULT 'active',
                created_at  TEXT NOT NULL,
                updated_at  TEXT NOT NULL
            )",
            [],
        )
        .expect("session table");
    // The full pre-blur-scoring image schema: every other
    // canonical column is present, only blur_score/is_blurry are
    // missing — the actual upgrade this PR's users hit, as opposed to
    // the much older legacy schema `migrate_upgrades_required_metadata_table_
    // preserving_rows` covers.
    env.conn
        .execute(
            "CREATE TABLE image (
                id            TEXT PRIMARY KEY,
                session_id    TEXT NOT NULL REFERENCES session(id),
                file_path     TEXT NOT NULL UNIQUE,
                location_lat  REAL,
                location_lon  REAL,
                captured_at   TEXT,
                gps_altitude_m REAL,
                width         INTEGER,
                height        INTEGER,
                format        TEXT,
                make          TEXT,
                camera_model  TEXT,
                source_path   TEXT,
                content_hash  TEXT,
                file_size     INTEGER,
                raw_sibling_id TEXT,
                analysis_ready INTEGER
            )",
            [],
        )
        .expect("pre-blur image table");
    let session_id = Uuid::new_v4().to_string();
    env.conn
        .execute(
            "INSERT INTO session (id, project_id, name, date_start, date_end, status, created_at, updated_at)
             VALUES (?1, ?2, 'S', '2026-09-18 07:12:00', '2026-09-18 07:12:00', 'active', '2026-09-18T07:12:00+00:00', '2026-09-18T07:12:00+00:00')",
            params![session_id, Uuid::new_v4().to_string()],
        )
        .expect("session row");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at,
                gps_altitude_m, width, height, format, make, camera_model, source_path,
                content_hash, file_size, raw_sibling_id, analysis_ready)
             VALUES (?1, ?2, '/library/old.jpg', -7.5, 110.0, '2026-09-18 07:12:00', 50.0, 4000,
                3000, 'jpeg', 'DJI', 'Mavic 3', '/originals/old.jpg', 'deadbeef', 1234, NULL, 1)",
            params![Uuid::new_v4().to_string(), session_id],
        )
        .expect("pre-blur image row");

    env.store.run_migrations().expect("migrate");

    let names = table_columns(&env.conn, "image");
    assert!(names.contains(&"blur_score".to_string()));
    assert!(names.contains(&"is_blurry".to_string()));

    let row = env
        .store
        .find_image_by_path("/library/old.jpg")
        .expect("row query after migration")
        .expect("row readable after migration");
    // Every pre-existing column survives the rebuild untouched...
    assert_eq!(row.content_hash.as_deref(), Some("deadbeef"));
    assert_eq!(row.width, Some(4000));
    assert_eq!(row.analysis_ready, Some(true));
    // ...and the two new columns are NULL, not an error or a default
    // that would misrepresent an unscored row as deliberately sharp.
    assert_eq!(row.blur_score, None);
    assert_eq!(row.is_blurry, None);
}

/// Creates the `session` table plus one row, so `image` rows have a
/// session to reference. Returns the session id.
fn seeded_session(conn: &Connection) -> String {
    conn.execute(
        "CREATE TABLE session (
            id          TEXT PRIMARY KEY,
            project_id  TEXT NOT NULL,
            name        TEXT NOT NULL,
            date_start  TEXT,
            date_end    TEXT,
            status      TEXT NOT NULL DEFAULT 'active',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        )",
        [],
    )
    .expect("session table");
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO session (id, project_id, name, date_start, date_end, status, created_at, updated_at)
         VALUES (?1, ?2, 'S', '2026-09-18 07:12:00', '2026-09-18 07:12:00', 'active', '2026-09-18T07:12:00+00:00', '2026-09-18T07:12:00+00:00')",
        params![id, Uuid::new_v4().to_string()],
    )
    .expect("session row");
    id
}

#[test]
fn rebuild_keeps_an_expression_default_on_a_custom_column() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    // NOT NULL location columns force a rebuild.
    env.conn
        .execute(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                location_lat REAL NOT NULL,
                location_lon REAL NOT NULL,
                captured_at TEXT NOT NULL,
                gps_altitude_m REAL,
                width INTEGER,
                height INTEGER,
                format TEXT,
                make TEXT,
                camera_model TEXT,
                imported_at TEXT DEFAULT (datetime('now')),
                score INTEGER NOT NULL DEFAULT 7
            )",
            [],
        )
        .expect("legacy table");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at)
             VALUES ('img-1', ?1, '/a.jpg', 1.0, 2.0, '2026-09-18 07:12:00')",
            params![session_id],
        )
        .expect("row");

    env.store
        .run_migrations()
        .expect("rebuild must not fail on the defaults");

    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path) VALUES ('img-2', ?1, '/b.jpg')",
            params![session_id],
        )
        .expect("insert relying on defaults");
    let (imported_at, score): (Option<String>, i64) = env
        .conn
        .query_row(
            "SELECT imported_at, score FROM image WHERE id = 'img-2'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("defaults applied");
    assert!(imported_at.is_some(), "expression default must survive");
    assert_eq!(score, 7);
}

#[test]
fn migration_refusal_preserves_custom_checks_and_foreign_keys() {
    for constraint in ["CHECK (extra > 0)", "REFERENCES session(id)"] {
        let env = raw_db();
        seeded_session(&env.conn);
        let ddl = format!("CREATE TABLE image (id TEXT PRIMARY KEY, extra INTEGER {constraint})");
        env.conn.execute(&ddl, []).expect("legacy table");
        let err = env
            .store
            .run_migrations()
            .expect_err("cannot preserve constraint");
        assert_eq!(err.code(), "MIGRATION_REFUSED");
        let stored: String = env
            .conn
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name='image'",
                [],
                |row| row.get(0),
            )
            .expect("original schema");
        assert_eq!(stored, ddl);
    }
}

#[test]
fn migration_keyword_guard_ignores_literals_quoted_names_and_comments() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute_batch(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                \"CHECK\" TEXT DEFAULT 'check',
                `STRICT` TEXT,
                [WITHOUT] TEXT,
                note TEXT DEFAULT 'CHECK COLLATE GENERATED STRICT WITHOUT CONFLICT AUTOINCREMENT DEFERRABLE'
                /* CHECK COLLATE GENERATED STRICT WITHOUT CONFLICT AUTOINCREMENT DEFERRABLE */
                -- CHECK COLLATE GENERATED STRICT WITHOUT CONFLICT AUTOINCREMENT DEFERRABLE
            )",
        )
        .expect("valid legacy table");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, \"CHECK\", `STRICT`, [WITHOUT], note)
             VALUES ('img-1', ?1, '/a.jpg', 'kept', 'quoted', 'bracketed', 'check')",
            params![session_id],
        )
        .expect("row");

    env.store
        .run_migrations()
        .expect("quoted keyword text must not block migration");

    let values: (String, String, String, String) = env
        .conn
        .query_row(
            "SELECT \"CHECK\", `STRICT`, [WITHOUT], note FROM image WHERE id='img-1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("custom values survive");
    assert_eq!(
        values,
        (
            "kept".into(),
            "quoted".into(),
            "bracketed".into(),
            "check".into()
        )
    );
}

#[test]
fn migration_preserves_hidden_rowid_values_and_gaps() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(LEGACY_REQUIRED_METADATA_DDL, [])
        .expect("table");
    env.conn
        .execute(
            "INSERT INTO image (rowid, id, session_id, file_path) VALUES (7, 'img-7', ?1, '/7.jpg')",
            params![session_id],
        )
        .expect("first row");
    env.conn
        .execute(
            "INSERT INTO image (rowid, id, session_id, file_path) VALUES (51, 'img-51', ?1, '/51.jpg')",
            params![session_id],
        )
        .expect("second row");

    env.store.run_migrations().expect("migrate");

    let rowids: Vec<i64> = env
        .conn
        .prepare("SELECT rowid FROM image ORDER BY rowid")
        .expect("query")
        .query_map([], |row| row.get(0))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("rowids");
    assert_eq!(rowids, vec![7, 51]);
}

#[test]
fn migration_preserves_hidden_rowid_when_rowid_name_is_shadowed() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                rowid TEXT
            )",
            [],
        )
        .expect("legacy table");
    env.conn
        .execute(
            "INSERT INTO image (_rowid_, id, session_id, file_path, rowid)
             VALUES (23, 'img-23', ?1, '/23.jpg', 'custom-rowid')",
            params![session_id],
        )
        .expect("row");

    env.store
        .run_migrations()
        .expect("migrate with fallback alias");

    let stored: (i64, String) = env
        .conn
        .query_row(
            "SELECT _rowid_, rowid FROM image WHERE id='img-23'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("rowid and custom column survive");
    assert_eq!(stored, (23, "custom-rowid".into()));
}

#[test]
fn unknown_session_status_is_reported_as_invalid_data() {
    let env = raw_db();
    let id = seeded_session(&env.conn);
    env.conn
        .execute("UPDATE session SET status='unknown'", [])
        .expect("legacy status");
    env.store.run_migrations().expect("migrate");
    let err = env
        .store
        .get_session(id.parse().expect("uuid"))
        .expect_err("invalid status");
    assert!(err.code() == "DB_ERROR");
}

#[test]
fn rebuild_refuses_a_custom_unique_column_without_losing_data() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                location_lat REAL NOT NULL,
                location_lon REAL NOT NULL,
                captured_at TEXT NOT NULL,
                gps_altitude_m REAL,
                width INTEGER,
                height INTEGER,
                format TEXT,
                make TEXT,
                camera_model TEXT,
                serial TEXT UNIQUE
            )",
            [],
        )
        .expect("legacy table");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at, serial)
             VALUES ('img-1', ?1, '/a.jpg', 1.0, 2.0, '2026-09-18 07:12:00', 'SN1')",
            params![session_id],
        )
        .expect("row");

    let err = env
        .store
        .run_migrations()
        .expect_err("unique custom column cannot be rebuilt");
    assert!(err.to_string().contains("serial"), "{err}");
    let serial: String = env
        .conn
        .query_row("SELECT serial FROM image", [], |row| row.get(0))
        .expect("original table untouched");
    assert_eq!(serial, "SN1");
}

#[test]
fn init_schema_keeps_custom_columns_and_data() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                location_lat REAL,
                location_lon REAL,
                captured_at TEXT,
                gps_altitude_m REAL,
                width INTEGER,
                height INTEGER,
                format TEXT,
                make TEXT,
                camera_model TEXT,
                user_notes TEXT
            )",
            [],
        )
        .expect("current image table with a custom column");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, user_notes)
             VALUES ('img-1', ?1, '/photos/a.jpg', 'IMPORTANT NOTE')",
            params![session_id],
        )
        .expect("row with a note");

    // A custom column is not a migration: the table is rebuilt nowhere.
    env.store.run_migrations().expect("init");
    let columns = table_columns(&env.conn, "image");
    assert!(columns.iter().any(|c| c == "user_notes"));
    let note: String = env
        .conn
        .query_row("SELECT user_notes FROM image", [], |row| row.get(0))
        .expect("note survives");
    assert_eq!(note, "IMPORTANT NOTE");

    env.store.run_migrations().expect("second init");
    let note: String = env
        .conn
        .query_row("SELECT user_notes FROM image", [], |row| row.get(0))
        .expect("note still there");
    assert_eq!(note, "IMPORTANT NOTE");
}

#[test]
fn init_schema_recovers_rows_stranded_in_image_new() {
    // State left behind by a killed rebuild: the only copy of the row is
    // in image_new, and no image table exists.
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            &format!("CREATE TABLE image_new ({})", image_table_columns_ddl()),
            [],
        )
        .expect("image_new");
    env.conn
        .execute(
            "INSERT INTO image_new (id, session_id, file_path)
             VALUES ('img-1', ?1, '/photos/old.jpg')",
            params![session_id],
        )
        .expect("row only in image_new");
    assert!(!table_exists(&env.conn, "image"));

    env.store.run_migrations().expect("recover");
    assert!(!table_exists(&env.conn, "image_new"));
    let path: String = env
        .conn
        .query_row("SELECT file_path FROM image", [], |row| row.get(0))
        .expect("row recovered");
    assert_eq!(path, "/photos/old.jpg");

    env.store.run_migrations().expect("second init");
    let path: String = env
        .conn
        .query_row("SELECT file_path FROM image", [], |row| row.get(0))
        .expect("row still there");
    assert_eq!(path, "/photos/old.jpg");
}

#[test]
fn empty_image_table_with_rows_in_image_new_keeps_the_rows() {
    // The bug as shipped: init_schema created an empty image table, so
    // the row in image_new was stranded and lost on the next start.
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            &format!("CREATE TABLE image ({})", image_table_columns_ddl()),
            [],
        )
        .expect("empty image table");
    env.conn
        .execute(
            &format!("CREATE TABLE image_new ({})", image_table_columns_ddl()),
            [],
        )
        .expect("image_new");
    env.conn
        .execute(
            "INSERT INTO image_new (id, session_id, file_path)
             VALUES ('img-1', ?1, '/photos/old.jpg')",
            params![session_id],
        )
        .expect("row only in image_new");

    env.store.run_migrations().expect("recover");
    assert!(!table_exists(&env.conn, "image_new"));
    let path: String = env
        .conn
        .query_row("SELECT file_path FROM image", [], |row| row.get(0))
        .expect("row recovered");
    assert_eq!(path, "/photos/old.jpg");
}

#[test]
fn image_with_rows_beats_leftover_image_new() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            &format!("CREATE TABLE image ({})", image_table_columns_ddl()),
            [],
        )
        .expect("image");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path) VALUES ('img-1', ?1, '/photos/keep.jpg')",
            params![session_id],
        )
        .expect("real row");
    env.conn
        .execute(
            &format!("CREATE TABLE image_new ({})", image_table_columns_ddl()),
            [],
        )
        .expect("image_new");
    env.conn
        .execute(
            "INSERT INTO image_new (id, session_id, file_path) VALUES ('img-2', ?1, '/photos/copy.jpg')",
            params![session_id],
        )
        .expect("leftover row");

    env.store.run_migrations().expect("init");
    assert!(!table_exists(&env.conn, "image_new"));
    let paths: Vec<String> = env
        .conn
        .prepare("SELECT file_path FROM image ORDER BY file_path")
        .and_then(|mut stmt| {
            stmt.query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .expect("list");
    assert_eq!(paths, vec!["/photos/keep.jpg".to_string()]);
}

#[test]
fn migrate_copies_custom_columns_when_rebuilding() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(
            "CREATE TABLE image (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                file_path TEXT NOT NULL UNIQUE,
                location_lat REAL NOT NULL,
                location_lon REAL NOT NULL,
                captured_at TEXT NOT NULL,
                user_notes TEXT
            )",
            [],
        )
        .expect("legacy image table with a custom column");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, captured_at, user_notes)
             VALUES ('img-1', ?1, '/photos/old.jpg', -7.5, 110.0, '2026-09-18 07:12:00', 'IMPORTANT NOTE')",
            params![session_id],
        )
        .expect("legacy row with a note");

    env.store.run_migrations().expect("migrate");

    let columns = table_columns(&env.conn, "image");
    assert!(columns.iter().any(|c| c == "user_notes"));
    let (lat, note): (Option<f64>, String) = env
        .conn
        .query_row("SELECT location_lat, user_notes FROM image", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .expect("row readable");
    assert_eq!(lat, Some(-7.5));
    assert_eq!(note, "IMPORTANT NOTE");
}

/// Legacy image storage without pairing or content hashes.
const LEGACY_REQUIRED_METADATA_DDL: &str = "CREATE TABLE image (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    file_path TEXT NOT NULL UNIQUE,
    location_lat REAL,
    location_lon REAL,
    captured_at TEXT,
    gps_altitude_m REAL,
    width INTEGER,
    height INTEGER,
    format TEXT,
    make TEXT,
    camera_model TEXT
)";

#[test]
fn migrates_required_metadata_schema_preserving_rows_and_values() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(LEGACY_REQUIRED_METADATA_DDL, [])
        .expect("legacy image table");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path, location_lat, location_lon,
                                captured_at, gps_altitude_m, width, height, format, make, camera_model)
             VALUES ('img-1', ?1, '/photos/flight.jpg', -7.52, 110.11,
                     '2026-09-18 07:12:00', 512.0, 4032, 3000, 'jpeg', 'DJI', 'FC7304')",
            params![session_id],
        )
        .expect("row of real image data");

    env.store.run_migrations().expect("migrate");

    let columns = table_columns(&env.conn, "image");
    for (canonical, _) in IMAGE_SCHEMA {
        assert!(
            columns.iter().any(|c| c == canonical),
            "column {canonical} present after migration"
        );
    }
    let row: (String, Option<f64>, Option<f64>, Option<f64>, i64, i64) = env
        .conn
        .query_row(
            "SELECT file_path, location_lat, location_lon, gps_altitude_m, width, height
             FROM image WHERE id = 'img-1'",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .expect("row readable");
    assert_eq!(row.0, "/photos/flight.jpg");
    assert_eq!(row.1, Some(-7.52));
    assert_eq!(row.2, Some(110.11));
    assert_eq!(row.3, Some(512.0));
    assert_eq!(row.4, 4032);
    assert_eq!(row.5, 3000);
    // Migration preserves an unknown content hash as NULL.
    assert!(env
        .store
        .known_hashes_for_project(project_of(&env.conn).parse().expect("uuid"))
        .expect("hash query")
        .is_empty());
}

fn project_of(conn: &Connection) -> String {
    conn.query_row("SELECT project_id FROM session", [], |row| row.get(0))
        .expect("one seeded session")
}

#[test]
fn migration_keeps_user_indexes() {
    let env = raw_db();
    let session_id = seeded_session(&env.conn);
    env.conn
        .execute(LEGACY_REQUIRED_METADATA_DDL, [])
        .expect("table");
    env.conn
        .execute(
            "INSERT INTO image (id, session_id, file_path) VALUES ('img-1', ?1, '/a.jpg')",
            params![session_id],
        )
        .expect("row");
    env.conn
        .execute(
            "CREATE INDEX idx_image_session_fast ON image (session_id, captured_at)",
            [],
        )
        .expect("user index");

    env.store.run_migrations().expect("migrate");

    let index_sql: String = env
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'idx_image_session_fast'",
            [],
            |row| row.get(0),
        )
        .expect("user index recreated");
    assert!(
        index_sql.to_lowercase().contains("session_id"),
        "original definition preserved: {index_sql}"
    );
    // And it is still a usable index over the rebuilt table.
    env.conn
        .query_row(
            "EXPLAIN QUERY PLAN SELECT file_path FROM image WHERE session_id = 'x'",
            [],
            |row| row.get::<_, String>(3),
        )
        .map(|plan| {
            assert!(
                plan.to_lowercase().contains("idx_image_session_fast"),
                "the planner uses the recreated index: {plan}"
            )
        })
        .expect("query plan");
}

#[test]
fn date_range_skips_undated_images() {
    let dated = img("2026-09-18T07:15:00");
    let mut undated = img("2026-09-20T10:00:00");
    undated.captured_at = None;
    // Only undated images: no range to derive.
    assert_eq!(compute_date_range(&[undated.clone()]), None);
    // Mixed: undated images are ignored.
    let (start, end) = compute_date_range(&[undated, dated]).unwrap();
    assert_eq!(start, end);
    assert_eq!(
        start,
        "2026-09-18T07:15:00".parse::<NaiveDateTime>().unwrap()
    );
}

#[test]
fn naive_datetime_db_round_trip_with_legacy_fallback() {
    let dt: NaiveDateTime = "2026-09-18T07:12:00".parse().unwrap();
    let stored = naive_to_db(dt);
    assert_eq!(stored, "2026-09-18T07:12:00");
    assert_eq!(naive_from_db(&stored).expect("round trip"), dt);
    // Legacy space-separated rows keep reading.
    assert_eq!(naive_from_db("2026-09-18 07:12:00").expect("legacy"), dt);
}

#[test]
fn recalculate_derives_range_from_stored_images() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");
    let dated = |path: &str, dt: &str| {
        let mut meta = full_metadata();
        meta.date_time_original = dt.parse().ok();
        image_from_metadata(Uuid::new_v4(), session.id, path.to_string(), &meta)
    };
    env.store
        .insert_image(&dated("/photos/a.jpg", "2026-09-20T10:00:00"))
        .expect("a");
    env.store
        .insert_image(&dated("/photos/b.jpg", "2026-09-18T07:15:00"))
        .expect("b");
    let meta = ImageMetadata {
        width: Some(10),
        height: Some(10),
        ..ImageMetadata::default()
    };
    env.store
        .insert_image(&image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/photos/c.jpg".to_string(),
            &meta,
        ))
        .expect("c undated");
    env.store
        .recalculate_session_date_range(session.id)
        .expect("recalc");
    let updated = env.store.get_session(session.id).expect("get");
    assert_eq!(
        updated.date_start.unwrap(),
        "2026-09-18T07:15:00".parse::<NaiveDateTime>().unwrap()
    );
    assert_eq!(
        updated.date_end.unwrap(),
        "2026-09-20T10:00:00".parse::<NaiveDateTime>().unwrap()
    );
}

#[test]
fn legacy_date_backfill_uses_images_without_touching_activity_time() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");
    let mut meta = full_metadata();
    meta.date_time_original = "2026-09-18T07:12:00".parse().ok();
    env.store
        .insert_image(&image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/legacy.jpg".into(),
            &meta,
        ))
        .expect("image");
    meta.date_time_original = "2026-09-18T07:13:00".parse().ok();
    let later = image_from_metadata(
        Uuid::new_v4(),
        session.id,
        "/legacy-space.jpg".into(),
        &meta,
    );
    env.store.insert_image(&later).expect("second image");
    env.conn
        .execute(
            "UPDATE image SET captured_at = '2026-09-18 07:13:00' WHERE id = ?1",
            params![later.id.to_string()],
        )
        .expect("legacy space-separated timestamp");
    let old_updated_at = session.updated_at;
    env.conn
        .execute(
            "UPDATE session SET date_start = '2026-12-01T00:00:00', date_end = '2026-12-01T00:00:00' WHERE id = ?1",
            params![session.id.to_string()],
        )
        .expect("legacy placeholder");
    env.conn
        .execute(
            "DELETE FROM schema_migration WHERE name = 'session_capture_date_range_v1'",
            [],
        )
        .expect("reset migration marker");

    env.store.run_migrations().expect("backfill");
    let migrated = env.store.get_session(session.id).expect("get");
    assert_eq!(
        migrated.date_start.unwrap(),
        "2026-09-18T07:12:00".parse().unwrap()
    );
    assert_eq!(
        migrated.date_end.unwrap(),
        "2026-09-18T07:13:00".parse().unwrap()
    );
    assert_eq!(migrated.updated_at, old_updated_at);
}

#[test]
fn foreign_keys_are_enforced() {
    let env = migrated_setup();
    let live = env
        .store
        .create_session(test_project(&env.store).id, None)
        .expect("live");
    let image = image_from_metadata(
        Uuid::new_v4(),
        live.id,
        "/photos/a.jpg".to_string(),
        &full_metadata(),
    );
    env.store.insert_image(&image).expect("image");
    assert!(
        env.store
            .insert_image(&image_row(Uuid::new_v4(), "/photos/orphan.jpg", None))
            .is_err(),
        "an image row must reference a session the database knows"
    );
}

#[test]
fn delete_session_removes_a_session_with_images() {
    let env = migrated_setup();
    let session = env
        .store
        .create_session(test_project(&env.store).id, None)
        .expect("session");
    for path in ["/lib/a.jpg", "/lib/b.jpg"] {
        env.store
            .insert_image(&image_row(session.id, path, None))
            .expect("image");
    }
    env.store
        .delete_session(session.id)
        .expect("cascade delete");
    assert!(matches!(
        env.store.get_session(session.id),
        Err(SessionError::NotFound { .. })
    ));
    assert_eq!(
        env.store.get_images_by_session(session.id).expect("images"),
        Vec::<Image>::new()
    );
}

#[test]
fn delete_session_of_missing_id_keeps_other_rows() {
    let env = migrated_setup();
    let kept = env
        .store
        .create_session(test_project(&env.store).id, None)
        .expect("kept session");
    for path in ["/lib/keep1.jpg", "/lib/keep2.jpg"] {
        env.store
            .insert_image(&image_row(kept.id, path, None))
            .expect("image");
    }

    assert!(matches!(
        env.store.delete_session(Uuid::new_v4()),
        Err(SessionError::NotFound { .. })
    ));
    assert!(env.store.get_session(kept.id).is_ok());
    assert_eq!(
        env.store
            .get_images_by_session(kept.id)
            .expect("images")
            .len(),
        2
    );
}

#[test]
fn assign_tolerates_a_deleted_previous_session() {
    let env = migrated_setup();
    // Foreign keys are off on connections that never enabled them; that
    // is how an image can outlive its session.
    env.conn
        .execute("PRAGMA foreign_keys = OFF", [])
        .expect("pragma");
    let project = test_project(&env.store);
    let live = env.store.create_session(project.id, None).expect("live");
    // The image still points at a session that no longer exists.
    let image = image_from_metadata(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "/photos/a.jpg".to_string(),
        &full_metadata(),
    );
    seed_image(&env.conn, &image).expect("image");

    env.store
        .assign_image_to_session(live.id, image.id)
        .expect("assign succeeds");
    let stored = env.store.get_image(image.id).expect("image");
    assert_eq!(stored.session_id, live.id);
}

#[test]
fn assign_rolls_back_when_the_target_session_is_missing() {
    let env = migrated_setup();
    // With foreign keys off the UPDATE itself succeeds, so only the
    // transaction can undo it when the recalculation then fails.
    env.store.disable_foreign_keys().expect("pragma");
    let project = test_project(&env.store);
    let original = env
        .store
        .create_session(project.id, None)
        .expect("original");
    let image = image_from_metadata(
        Uuid::new_v4(),
        original.id,
        "/photos/a.jpg".to_string(),
        &full_metadata(),
    );
    env.store.insert_image(&image).expect("image");

    let err = env
        .store
        .assign_image_to_session(Uuid::new_v4(), image.id)
        .unwrap_err();
    assert!(matches!(err, SessionError::NotFound { .. }));
    let stored = env.store.get_image(image.id).expect("image");
    assert_eq!(stored.session_id, original.id, "the move must roll back");
}

#[test]
fn emptied_session_has_unknown_capture_range() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let source = env.store.create_session(project.id, None).expect("source");
    let target = env.store.create_session(project.id, None).expect("target");
    let mut meta = full_metadata();
    meta.date_time_original = "2026-09-18T07:12:00".parse().ok();
    let image = image_from_metadata(Uuid::new_v4(), source.id, "/a.jpg".to_string(), &meta);
    env.store.insert_image(&image).expect("image");
    env.store
        .recalculate_session_date_range(source.id)
        .expect("recalc");
    let with_image = env.store.get_session(source.id).expect("get");
    assert_eq!(
        with_image.date_start.unwrap(),
        "2026-09-18T07:12:00".parse::<NaiveDateTime>().unwrap()
    );

    env.store
        .assign_image_to_session(target.id, image.id)
        .expect("move");

    let emptied = env.store.get_session(source.id).expect("get");
    assert_eq!(emptied.date_start, None);
    assert_eq!(emptied.date_end, None);
    let moved = env.store.get_session(target.id).expect("get");
    assert_eq!(
        moved.date_start.unwrap(),
        "2026-09-18T07:12:00".parse::<NaiveDateTime>().unwrap()
    );
}

#[test]
fn delete_project_atomically_cascades_sessions_and_images() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let s1 = env.store.create_session(project.id, None).expect("s1");
    let s2 = env.store.create_session(project.id, None).expect("s2");

    let img1 = image_from_metadata(
        Uuid::new_v4(),
        s1.id,
        "/a.jpg".to_string(),
        &full_metadata(),
    );
    let img2 = image_from_metadata(
        Uuid::new_v4(),
        s2.id,
        "/b.jpg".to_string(),
        &full_metadata(),
    );
    env.store.insert_image(&img1).expect("img1");
    env.store.insert_image(&img2).expect("img2");

    env.store
        .delete_project(project.id)
        .expect("delete project");

    assert!(matches!(
        env.store.get_project(project.id),
        Err(SessionError::ProjectNotFound { .. })
    ));
    assert!(matches!(
        env.store.get_session(s1.id),
        Err(SessionError::NotFound { .. })
    ));
    assert!(matches!(
        env.store.get_session(s2.id),
        Err(SessionError::NotFound { .. })
    ));
    assert!(matches!(
        env.store.get_image(img1.id),
        Err(SessionError::ImageNotFound { .. })
    ));
    assert!(matches!(
        env.store.get_image(img2.id),
        Err(SessionError::ImageNotFound { .. })
    ));
}

#[test]
fn moving_a_row_unlinks_the_pair_and_demotes_a_left_behind_dng() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let source = env
        .store
        .create_session(project.id, None)
        .expect("source session");
    let target = env
        .store
        .create_session(project.id, None)
        .expect("target session");

    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let mut jpeg = image_from_metadata(
        jpeg_id,
        source.id,
        "/lib/a.jpg".to_string(),
        &full_metadata(),
    );
    jpeg.format = Some("jpeg".to_string());
    jpeg.raw_sibling_id = Some(dng_id);
    jpeg.analysis_ready = Some(true);
    let mut dng = image_from_metadata(
        dng_id,
        source.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    dng.analysis_ready = Some(true);
    env.store.insert_image(&jpeg).expect("jpeg row");
    env.store.insert_image(&dng).expect("dng row");

    env.store
        .move_image_row(jpeg_id, target.id, "/lib/target/a.jpg")
        .expect("move");

    let moved = env.store.get_image(jpeg_id).expect("moved row");
    assert_eq!(moved.session_id, target.id);
    assert_eq!(moved.file_path, "/lib/target/a.jpg");
    assert_eq!(moved.raw_sibling_id, None, "a moved image leaves its pair");
    let partner = env.store.get_image(dng_id).expect("partner row");
    assert_eq!(partner.raw_sibling_id, None);
    assert_eq!(
        partner.analysis_ready,
        Some(false),
        "a dng whose jpeg moved away is not analysable"
    );
}

#[test]
fn moving_a_dng_demotes_it_and_keeps_the_jpeg_analysable() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let source = env
        .store
        .create_session(project.id, None)
        .expect("source session");
    let target = env
        .store
        .create_session(project.id, None)
        .expect("target session");

    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let mut jpeg = image_from_metadata(
        jpeg_id,
        source.id,
        "/lib/a.jpg".to_string(),
        &full_metadata(),
    );
    jpeg.format = Some("jpeg".to_string());
    jpeg.raw_sibling_id = Some(dng_id);
    jpeg.analysis_ready = Some(true);
    let mut dng = image_from_metadata(
        dng_id,
        source.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    dng.analysis_ready = Some(true);
    env.store.insert_image(&jpeg).expect("jpeg row");
    env.store.insert_image(&dng).expect("dng row");

    env.store
        .move_image_row(dng_id, target.id, "/lib/target/a.dng")
        .expect("move");

    let moved = env.store.get_image(dng_id).expect("moved row");
    assert_eq!(moved.session_id, target.id);
    assert_eq!(moved.raw_sibling_id, None, "a moved image leaves its pair");
    assert_eq!(
        moved.analysis_ready,
        Some(false),
        "a moved dng is a lone dng and not analysable"
    );
    let partner = env.store.get_image(jpeg_id).expect("partner row");
    assert_eq!(partner.raw_sibling_id, None);
    assert_eq!(
        partner.analysis_ready,
        Some(true),
        "the jpeg left behind stays analysable"
    );
}

#[test]
fn deleting_a_row_keeps_a_surviving_jpeg_analysable() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let mut jpeg = image_from_metadata(
        jpeg_id,
        session.id,
        "/lib/a.jpg".to_string(),
        &full_metadata(),
    );
    jpeg.format = Some("jpeg".to_string());
    jpeg.raw_sibling_id = Some(dng_id);
    jpeg.analysis_ready = Some(true);
    let mut dng = image_from_metadata(
        dng_id,
        session.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    dng.analysis_ready = Some(true);
    env.store.insert_image(&jpeg).expect("jpeg row");
    env.store.insert_image(&dng).expect("dng row");

    let deleted = env.store.delete_image_row(dng_id).expect("delete dng");
    assert_eq!(deleted.id, dng_id);
    assert_eq!(deleted.session_id, session.id);
    assert_eq!(deleted.file_path, "/lib/a.dng");

    assert!(matches!(
        env.store.get_image(dng_id),
        Err(SessionError::ImageNotFound { .. })
    ));
    let jpeg = env.store.get_image(jpeg_id).expect("jpeg survives");
    assert_eq!(jpeg.raw_sibling_id, None);
    assert_eq!(
        jpeg.analysis_ready,
        Some(true),
        "a lone jpeg stays analysable"
    );
}

#[test]
fn deleting_a_jpeg_clears_is_blurry_on_an_unscored_dng() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let mut jpeg = image_from_metadata(
        jpeg_id,
        session.id,
        "/lib/a.jpg".to_string(),
        &full_metadata(),
    );
    jpeg.format = Some("jpeg".to_string());
    jpeg.raw_sibling_id = Some(dng_id);
    jpeg.analysis_ready = Some(true);
    jpeg.blur_score = Some(15.0);
    jpeg.is_blurry = Some(true);

    let mut dng = image_from_metadata(
        dng_id,
        session.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    dng.analysis_ready = Some(true);
    dng.blur_score = None;
    dng.is_blurry = Some(true);

    env.store.insert_image(&jpeg).expect("jpeg row");
    env.store.insert_image(&dng).expect("dng row");

    env.store.delete_image_row(jpeg_id).expect("delete jpeg");

    let dng = env.store.get_image(dng_id).expect("dng survives");
    assert_eq!(dng.raw_sibling_id, None);
    assert_eq!(dng.analysis_ready, Some(false));
    assert_eq!(
        dng.is_blurry, None,
        "an unscored lone dng must have is_blurry cleared"
    );
}

#[test]
fn link_sibling_points_an_unpaired_row_back_at_its_new_sibling() {
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut dng = image_from_metadata(
        dng_id,
        session.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.analysis_ready = Some(false);
    env.store.insert_image(&dng).expect("dng row");

    let jpeg_id = Uuid::new_v4();
    env.store.link_sibling(dng_id, jpeg_id).expect("link");

    let dng = env.store.get_image(dng_id).expect("dng row");
    assert_eq!(dng.raw_sibling_id, Some(jpeg_id));
    assert_eq!(
        dng.analysis_ready,
        Some(true),
        "linking a dng flips it to analysis-ready"
    );
}

#[test]
fn link_sibling_refuses_a_row_that_is_already_paired() {
    // The race the reviewer flagged: `unpaired_images_for_session` is
    // read before the caller's transaction begins, so another writer
    // could have paired `dng_id` in between. Silently overwriting that
    // link would leave the other writer's row pointing at a sibling
    // that no longer points back.
    let env = migrated_setup();
    let project = test_project(&env.store);
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let first_jpeg_id = Uuid::new_v4();
    let mut dng = image_from_metadata(
        dng_id,
        session.id,
        "/lib/a.dng".to_string(),
        &full_metadata(),
    );
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(first_jpeg_id);
    env.store.insert_image(&dng).expect("dng row");

    let second_jpeg_id = Uuid::new_v4();
    let err = env
        .store
        .link_sibling(dng_id, second_jpeg_id)
        .expect_err("already-paired row must not be overwritten");
    assert!(matches!(err, SessionError::Storage(_)));

    let dng = env.store.get_image(dng_id).expect("dng row");
    assert_eq!(
        dng.raw_sibling_id,
        Some(first_jpeg_id),
        "the original link must survive the refused overwrite"
    );
}

#[test]
fn link_sibling_refuses_a_row_that_no_longer_exists() {
    let env = migrated_setup();
    let err = env
        .store
        .link_sibling(Uuid::new_v4(), Uuid::new_v4())
        .expect_err("a deleted/nonexistent sibling must not succeed silently");
    assert!(matches!(err, SessionError::Storage(_)));
}

#[test]
fn project_deletion_rejects_a_missing_project() {
    let env = migrated_setup();
    let missing = Uuid::new_v4();
    assert!(matches!(
        env.store.delete_project(missing),
        Err(SessionError::ProjectNotFound { project_id }) if project_id == missing
    ));
}

#[test]
fn adding_a_nullable_column_keeps_links_from_other_tables() {
    let env = migrated_setup();
    // A database from before `exposure_status`, already referenced by Module 3.
    env.conn
        .execute_batch(
            "ALTER TABLE image DROP COLUMN exposure_status;
             INSERT INTO session (id, project_id, name, status, created_at, updated_at)
                 VALUES ('s', 'p', 'n', 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO image (id, session_id, file_path) VALUES ('i', 's', '/a.jpg');
             CREATE TABLE photo (image_id TEXT REFERENCES image(id) ON DELETE SET NULL);
             INSERT INTO photo VALUES ('i');",
        )
        .unwrap();

    env.store.run_migrations().unwrap();

    let linked: String = env
        .conn
        .query_row("SELECT image_id FROM photo", [], |row| row.get(0))
        .unwrap();
    assert_eq!(linked, "i");
    let status: Option<String> = env
        .conn
        .query_row("SELECT exposure_status FROM image", [], |row| row.get(0))
        .unwrap();
    assert_eq!(status, None);
}
