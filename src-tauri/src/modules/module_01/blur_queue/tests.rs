use super::*;
use crate::models::session::Image;
use crate::modules::module_01::flight_session::insert_image;
use crate::modules::module_01::test_support::{seed_project, seed_session};

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory db");
    crate::modules::module_01::flight_session::init_schema(&conn).expect("init schema");
    migrate_blur_queue_schema(&conn).expect("migrate blur_queue schema");
    conn
}

fn image_row(session_id: Uuid, file_path: &str) -> Image {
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
        content_hash: None,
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

#[test]
fn copy_paired_dng_scores_copies_a_scored_jpegs_score_to_its_dng() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg");
    jpeg.blur_score = Some(42.0);
    jpeg.raw_sibling_id = Some(dng_id);
    let jpeg_id = jpeg.id;
    insert_image(&conn, &jpeg).expect("insert jpeg");

    let mut dng = image_row(session.id, "/photos/pair.dng");
    dng.id = dng_id;
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    insert_image(&conn, &dng).expect("insert dng");

    copy_paired_dng_scores(&conn, session.id).expect("copy scores");

    let dng_row =
        crate::modules::module_01::flight_session::get_image(&conn, dng_id).expect("get dng");
    assert_eq!(dng_row.blur_score, Some(42.0));
}

#[test]
fn copy_paired_dng_scores_leaves_the_dng_null_when_the_jpeg_is_unscored() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg");
    jpeg.raw_sibling_id = Some(dng_id);
    let jpeg_id = jpeg.id;
    insert_image(&conn, &jpeg).expect("insert jpeg");

    let mut dng = image_row(session.id, "/photos/pair.dng");
    dng.id = dng_id;
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    insert_image(&conn, &dng).expect("insert dng");

    copy_paired_dng_scores(&conn, session.id).expect("copy scores");

    let dng_row =
        crate::modules::module_01::flight_session::get_image(&conn, dng_id).expect("get dng");
    assert_eq!(dng_row.blur_score, None);
}

#[test]
fn copy_paired_dng_scores_updates_an_already_copied_score_when_the_jpeg_is_rescored() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg");
    jpeg.blur_score = Some(42.0);
    jpeg.raw_sibling_id = Some(dng_id);
    let jpeg_id = jpeg.id;
    insert_image(&conn, &jpeg).expect("insert jpeg");

    let mut dng = image_row(session.id, "/photos/pair.dng");
    dng.id = dng_id;
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    // Already carries a (now stale) copied score from an earlier run.
    dng.blur_score = Some(42.0);
    insert_image(&conn, &dng).expect("insert dng");

    conn.execute(
        "UPDATE image SET blur_score = 10.0 WHERE id = ?1",
        params![jpeg_id.to_string()],
    )
    .expect("rescore jpeg");

    copy_paired_dng_scores(&conn, session.id).expect("copy scores");

    let dng_row =
        crate::modules::module_01::flight_session::get_image(&conn, dng_id).expect("get dng");
    assert_eq!(
        dng_row.blur_score,
        Some(10.0),
        "the dng's score must track a rescored jpeg, not just fill once"
    );
}

#[test]
fn legacy_dng_pruning_is_separate_from_pending_query() {
    // Simulates a `blur_queue` row written before DNGs were excluded at
    // insert time (or a row left over from an older build) — it must be
    // self-healed away rather than handed to a scorer that cannot
    // produce a meaningful score from a raw file.
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");

    let mut dng = image_row(session.id, "/photos/lone.dng");
    dng.format = Some("dng".to_string());
    let dng_id = dng.id;
    insert_image(&conn, &dng).expect("insert dng");
    enqueue(&conn, session.id, &[dng_id]).expect("enqueue");

    let pending = pending_for_session(&conn, session.id).expect("pending");
    assert!(pending.is_empty(), "the dng row must not be scored");
    assert!(is_queued(&conn, dng_id).expect("queued before explicit prune"));
    prune_unscorable_for_session(&conn, session.id).expect("prune legacy row");
    assert!(
        !is_queued(&conn, dng_id).expect("is_queued"),
        "the dng row must be dequeued, not merely skipped"
    );
}

#[test]
fn finalization_and_scores_are_retried_from_durable_session_queue() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");
    queue_finalization(&conn, session.id).expect("queue marker");
    assert_eq!(
        pending_sessions(&conn).expect("read queue"),
        vec![session.id]
    );
    finalize_session(&conn, session.id).expect("finish");
    assert!(!finalization_pending(&conn, session.id).expect("marker cleared"));
    assert!(pending_sessions(&conn).expect("empty queue").is_empty());
}

#[test]
fn failed_finalization_rolls_back_score_mirror_and_classification() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");
    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg");
    jpeg.id = jpeg_id;
    jpeg.format = Some("jpeg".to_string());
    jpeg.raw_sibling_id = Some(dng_id);
    jpeg.blur_score = Some(12.0);
    let mut dng = image_row(session.id, "/photos/pair.dng");
    dng.id = dng_id;
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(jpeg_id);
    dng.blur_score = Some(88.0);
    dng.is_blurry = Some(true);
    insert_image(&conn, &jpeg).expect("insert jpeg");
    insert_image(&conn, &dng).expect("insert dng");
    queue_finalization(&conn, session.id).expect("queue marker");
    conn.execute_batch(
        "CREATE TRIGGER fail_finalize BEFORE DELETE ON blur_finalize_queue
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    )
    .expect("trigger");

    assert!(finalize_session(&conn, session.id).is_err());
    let unchanged =
        crate::modules::module_01::flight_session::get_image(&conn, dng_id).expect("read dng");
    assert_eq!(unchanged.blur_score, Some(88.0), "score mirror rolled back");
    assert_eq!(
        unchanged.is_blurry,
        Some(true),
        "classification rolled back"
    );
    assert!(finalization_pending(&conn, session.id).expect("marker remains"));

    conn.execute_batch("DROP TRIGGER fail_finalize")
        .expect("drop trigger");
    finalize_session(&conn, session.id).expect("retry finalization");
    let finalized = crate::modules::module_01::flight_session::get_image(&conn, dng_id)
        .expect("read finalized dng");
    assert_eq!(finalized.blur_score, Some(12.0));
    assert!(!finalization_pending(&conn, session.id).expect("marker cleared"));
}

#[test]
fn pending_sessions_surfaces_malformed_queue_ids() {
    let conn = memory_db();
    conn.execute(
        "INSERT INTO blur_finalize_queue(session_id, queued_at) VALUES ('not-a-uuid', 'now')",
        [],
    )
    .expect("insert malformed id");
    assert!(
        pending_sessions(&conn).is_err(),
        "corrupt row must not be silently skipped"
    );
}

#[test]
fn score_recorded_after_move_uses_the_images_current_session() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let source = seed_session(&conn, project.id, None).expect("source");
    let target = seed_session(&conn, project.id, None).expect("target");
    let mut image = image_row(source.id, "/photos/moving.jpg");
    image.format = Some("jpeg".to_string());
    let image_id = image.id;
    insert_image(&conn, &image).expect("insert image");
    enqueue(&conn, source.id, &[image_id]).expect("queue score");

    super::super::flight_session::move_image_row(&conn, image_id, target.id, "/photos/moved.jpg")
        .expect("move before score returns");
    record_score(&conn, image_id, Some(11.0)).expect("store late score");

    assert!(finalization_pending(&conn, target.id).expect("target marker"));
    let target_work = pending_for_session(&conn, target.id).expect("target pending query");
    assert!(target_work.is_empty(), "the late score consumes moved work");
}

#[test]
fn score_returning_after_image_delete_prunes_its_orphan_queue_row() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");
    let mut image = image_row(session.id, "/photos/deleted.jpg");
    image.format = Some("jpeg".to_string());
    let image_id = image.id;
    insert_image(&conn, &image).expect("insert image");
    enqueue(&conn, session.id, &[image_id]).expect("queue score");

    super::super::flight_session::delete_image_row(&conn, image_id)
        .expect("delete while score is in flight");
    record_score(&conn, image_id, Some(11.0)).expect("discard late result");

    assert!(!is_queued(&conn, image_id).expect("orphan pruned"));
    assert!(finalization_pending(&conn, session.id).expect("deletion marker remains"));
}

#[test]
fn standalone_dng_count_counts_only_dngs_without_a_sibling() {
    let conn = memory_db();
    let project = seed_project(&conn, "proj".to_string(), None).expect("project");
    let session = seed_session(&conn, project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let mut jpeg = image_row(session.id, "/photos/pair.jpg");
    jpeg.raw_sibling_id = Some(dng_id);
    let jpeg_id = jpeg.id;
    insert_image(&conn, &jpeg).expect("insert jpeg");

    let mut paired_dng = image_row(session.id, "/photos/pair.dng");
    paired_dng.id = dng_id;
    paired_dng.format = Some("dng".to_string());
    paired_dng.raw_sibling_id = Some(jpeg_id);
    insert_image(&conn, &paired_dng).expect("insert paired dng");

    let mut standalone_dng = image_row(session.id, "/photos/lone.dng");
    standalone_dng.format = Some("dng".to_string());
    insert_image(&conn, &standalone_dng).expect("insert standalone dng");

    let count = standalone_dng_count(&conn, session.id).expect("count");
    assert_eq!(
        count, 1,
        "only the standalone dng counts; jpeg and paired dng do not"
    );
}
