use rusqlite::{params, Connection};

use super::*;
use crate::models::session::Image;
use crate::modules::module_01::blur_detection::ImageScores;
use crate::modules::module_01::orm::SessionStore;

struct TestStore {
    _dir: tempfile::TempDir,
    conn: Connection,
    store: SessionStore,
}

fn test_store() -> TestStore {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("blur_queue.db");
    let store = SessionStore::new(path.clone());
    store.run_migrations().expect("run migrations");
    let conn = Connection::open(&path).expect("sqlite db");
    TestStore {
        _dir: dir,
        conn,
        store,
    }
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
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let jpeg = Image {
        blur_score: Some(42.0),
        raw_sibling_id: Some(dng_id),
        ..image_row(session.id, "/photos/pair.jpg")
    };
    env.store.insert_image(&jpeg).expect("insert jpeg");

    let dng = Image {
        id: dng_id,
        format: Some("dng".to_string()),
        raw_sibling_id: Some(jpeg.id),
        ..image_row(session.id, "/photos/pair.dng")
    };
    env.store.insert_image(&dng).expect("insert dng");

    env.store
        .copy_paired_dng_scores(session.id)
        .expect("copy scores");

    let dng_row = env.store.get_image(dng_id).expect("get dng");
    assert_eq!(dng_row.blur_score, Some(42.0));
}

#[test]
fn copy_paired_dng_scores_leaves_the_dng_null_when_the_jpeg_is_unscored() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let jpeg = Image {
        raw_sibling_id: Some(dng_id),
        ..image_row(session.id, "/photos/pair.jpg")
    };
    env.store.insert_image(&jpeg).expect("insert jpeg");

    let dng = Image {
        id: dng_id,
        format: Some("dng".to_string()),
        raw_sibling_id: Some(jpeg.id),
        ..image_row(session.id, "/photos/pair.dng")
    };
    env.store.insert_image(&dng).expect("insert dng");

    env.store
        .copy_paired_dng_scores(session.id)
        .expect("copy scores");

    let dng_row = env.store.get_image(dng_id).expect("get dng");
    assert_eq!(dng_row.blur_score, None);
}

#[test]
fn copy_paired_dng_scores_updates_an_already_copied_score_when_the_jpeg_is_rescored() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let jpeg = Image {
        blur_score: Some(42.0),
        raw_sibling_id: Some(dng_id),
        ..image_row(session.id, "/photos/pair.jpg")
    };
    env.store.insert_image(&jpeg).expect("insert jpeg");

    let dng = Image {
        id: dng_id,
        format: Some("dng".to_string()),
        raw_sibling_id: Some(jpeg.id),
        // Already carries a (now stale) copied score from an earlier run.
        blur_score: Some(42.0),
        ..image_row(session.id, "/photos/pair.dng")
    };
    env.store.insert_image(&dng).expect("insert dng");

    env.conn
        .execute(
            "UPDATE image SET blur_score = 10.0 WHERE id = ?1",
            params![jpeg.id.to_string()],
        )
        .expect("rescore jpeg");

    env.store
        .copy_paired_dng_scores(session.id)
        .expect("copy scores");

    let dng_row = env.store.get_image(dng_id).expect("get dng");
    assert_eq!(
        dng_row.blur_score,
        Some(10.0),
        "the dng's score must track a rescored jpeg, not just fill once"
    );
}

#[test]
fn legacy_dng_pruning_is_separate_from_pending_query() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");

    let dng = Image {
        format: Some("dng".to_string()),
        ..image_row(session.id, "/photos/lone.dng")
    };
    env.store.insert_image(&dng).expect("insert dng");
    env.store
        .enqueue_blur_images(session.id, &[dng.id])
        .expect("enqueue");

    let pending = env
        .store
        .pending_blur_for_session(session.id)
        .expect("pending");
    assert!(pending.is_empty(), "the dng row must not be scored");
    assert!(env
        .store
        .is_blur_queued(dng.id)
        .expect("queued before explicit prune"));
    env.store
        .prune_unscorable_blur_for_session(session.id)
        .expect("prune legacy row");
    assert!(
        !env.store.is_blur_queued(dng.id).expect("is_queued"),
        "the dng row must be dequeued, not merely skipped"
    );
}

#[test]
fn finalization_and_scores_are_retried_from_durable_session_queue() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");
    env.store
        .queue_blur_finalization(session.id)
        .expect("queue marker");
    assert_eq!(
        env.store.pending_blur_sessions().expect("read queue"),
        vec![session.id]
    );
    env.store.finalize_blur_session(session.id).expect("finish");
    assert!(!env
        .store
        .blur_finalization_pending(session.id)
        .expect("marker cleared"));
    assert!(env
        .store
        .pending_blur_sessions()
        .expect("empty queue")
        .is_empty());
}

#[test]
fn failed_finalization_rolls_back_score_mirror_and_classification() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");
    let jpeg_id = Uuid::new_v4();
    let dng_id = Uuid::new_v4();
    let jpeg = Image {
        id: jpeg_id,
        format: Some("jpeg".to_string()),
        raw_sibling_id: Some(dng_id),
        blur_score: Some(12.0),
        ..image_row(session.id, "/photos/pair.jpg")
    };
    let dng = Image {
        id: dng_id,
        format: Some("dng".to_string()),
        raw_sibling_id: Some(jpeg_id),
        blur_score: Some(88.0),
        is_blurry: Some(true),
        ..image_row(session.id, "/photos/pair.dng")
    };
    env.store.insert_image(&jpeg).expect("insert jpeg");
    env.store.insert_image(&dng).expect("insert dng");
    env.store
        .queue_blur_finalization(session.id)
        .expect("queue marker");
    env.conn
        .execute_batch(
            "CREATE TRIGGER fail_finalize BEFORE DELETE ON blur_finalize_queue
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
        )
        .expect("trigger");

    assert!(env.store.finalize_blur_session(session.id).is_err());
    let unchanged = env.store.get_image(dng_id).expect("read dng");
    assert_eq!(unchanged.blur_score, Some(88.0), "score mirror rolled back");
    assert_eq!(
        unchanged.is_blurry,
        Some(true),
        "classification rolled back"
    );
    assert!(env
        .store
        .blur_finalization_pending(session.id)
        .expect("marker remains"));

    env.conn
        .execute_batch("DROP TRIGGER fail_finalize")
        .expect("drop trigger");
    env.store
        .finalize_blur_session(session.id)
        .expect("retry finalization");
    let finalized = env.store.get_image(dng_id).expect("read finalized dng");
    assert_eq!(finalized.blur_score, Some(12.0));
    assert!(!env
        .store
        .blur_finalization_pending(session.id)
        .expect("marker cleared"));
}

#[test]
fn pending_sessions_surfaces_malformed_queue_ids() {
    let env = test_store();
    env.conn
        .execute(
            "INSERT INTO blur_finalize_queue(session_id, queued_at) VALUES ('not-a-uuid', 'now')",
            [],
        )
        .expect("insert malformed id");
    assert!(
        env.store.pending_blur_sessions().is_err(),
        "corrupt row must not be silently skipped"
    );
}

#[test]
fn score_recorded_after_move_uses_the_images_current_session() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let source = env.store.create_session(project.id, None).expect("source");
    let target = env.store.create_session(project.id, None).expect("target");
    let image = Image {
        format: Some("jpeg".to_string()),
        ..image_row(source.id, "/photos/moving.jpg")
    };
    env.store.insert_image(&image).expect("insert image");
    env.store
        .enqueue_blur_images(source.id, &[image.id])
        .expect("queue score");

    env.store
        .move_image_row(image.id, target.id, "/photos/moved.jpg")
        .expect("move before score returns");
    env.store
        .record_blur_and_exposure(
            image.id,
            ImageScores {
                blur: Some(11.0),
                exposure: None,
            },
        )
        .expect("store late score");

    assert!(env
        .store
        .blur_finalization_pending(target.id)
        .expect("target marker"));
    let target_work = env
        .store
        .pending_blur_for_session(target.id)
        .expect("target pending query");
    assert!(target_work.is_empty(), "the late score consumes moved work");
}

#[test]
fn score_returning_after_image_delete_prunes_its_orphan_queue_row() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");
    let image = Image {
        format: Some("jpeg".to_string()),
        ..image_row(session.id, "/photos/deleted.jpg")
    };
    env.store.insert_image(&image).expect("insert image");
    env.store
        .enqueue_blur_images(session.id, &[image.id])
        .expect("queue score");

    env.store
        .delete_image_row(image.id)
        .expect("delete while score is in flight");
    env.store
        .record_blur_and_exposure(
            image.id,
            ImageScores {
                blur: Some(11.0),
                exposure: None,
            },
        )
        .expect("discard late result");

    assert!(!env.store.is_blur_queued(image.id).expect("orphan pruned"));
    assert!(env
        .store
        .blur_finalization_pending(session.id)
        .expect("deletion marker remains"));
}

#[test]
fn standalone_dng_count_counts_only_dngs_without_a_sibling() {
    let env = test_store();
    let project = env
        .store
        .create_project("proj".to_string(), None)
        .expect("project");
    let session = env.store.create_session(project.id, None).expect("session");

    let dng_id = Uuid::new_v4();
    let jpeg = Image {
        raw_sibling_id: Some(dng_id),
        ..image_row(session.id, "/photos/pair.jpg")
    };
    env.store.insert_image(&jpeg).expect("insert jpeg");

    let paired_dng = Image {
        id: dng_id,
        format: Some("dng".to_string()),
        raw_sibling_id: Some(jpeg.id),
        ..image_row(session.id, "/photos/pair.dng")
    };
    env.store
        .insert_image(&paired_dng)
        .expect("insert paired dng");

    let standalone_dng = Image {
        format: Some("dng".to_string()),
        ..image_row(session.id, "/photos/lone.dng")
    };
    env.store
        .insert_image(&standalone_dng)
        .expect("insert standalone dng");

    let count = env.store.standalone_dng_count(session.id).expect("count");
    assert_eq!(
        count, 1,
        "only the standalone dng counts; jpeg and paired dng do not"
    );
}
