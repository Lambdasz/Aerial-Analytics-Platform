//! Unit tests for import job lifecycle and staging cleanup (`job_lifecycle_io`).

use std::fs;

use diesel::prelude::*;

use crate::modules::module_03::orm_schema::import_job;
use crate::modules::module_03::ortho_source::ortho_constants::MAX_JOB_HISTORY_RETENTION;
use crate::modules::module_03::ortho_source::ortho_metadata_struct::JobRecord;
use crate::modules::module_03::ortho_source::runtime::job_lifecycle_io::{
    cleanup_stale_import_jobs_with_conn, load_job_record_with_conn, save_job_record_with_conn,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

fn make_job(id: &str, status: &str, updated_at: &str) -> JobRecord {
    JobRecord {
        job_id: id.to_string(),
        status: status.to_string(),
        stage: "validasi".to_string(),
        progress_percent: 10.0,
        message: "Memproses".to_string(),
        created_at: "2026-12-06T00:00:00Z".to_string(),
        updated_at: updated_at.to_string(),
        error: None,
        result_image_id: None,
    }
}

#[test]
fn test_save_and_load_job_record_preserves_created_at_on_upsert() {
    let mut conn = open_in_memory_orm_db();
    let initial = make_job("job_1", "running", "2026-12-06T00:00:01Z");
    save_job_record_with_conn(&mut conn, &initial).expect("insert job");

    let updated = JobRecord {
        status: "completed".to_string(),
        stage: "selesai".to_string(),
        progress_percent: 100.0,
        created_at: "2026-12-06T99:99:99Z".to_string(),
        updated_at: "2026-12-06T00:01:00Z".to_string(),
        ..initial
    };
    save_job_record_with_conn(&mut conn, &updated).expect("update job");

    let loaded = load_job_record_with_conn(&mut conn, "job_1")
        .expect("load job")
        .expect("job exists");
    assert_eq!(loaded.status, "completed");
    assert_eq!(loaded.stage, "selesai");
    assert_eq!(loaded.created_at, "2026-12-06T00:00:00Z");
    assert_eq!(loaded.updated_at, "2026-12-06T00:01:00Z");
}

#[test]
fn test_cleanup_marks_running_interrupted_enforces_retention_and_purges_staging_and_legacy() {
    let mut conn = open_in_memory_orm_db();
    let temp = tempfile::tempdir().expect("tempdir");
    let images_dir = temp.path().join("images");
    let staging_dir = images_dir.join(".staging_job_stale");
    let legacy_jobs_dir = temp.path().join(".jobs");
    fs::create_dir_all(&staging_dir).expect("create staging");
    fs::create_dir_all(&legacy_jobs_dir).expect("create legacy jobs");
    fs::write(legacy_jobs_dir.join("old.json"), "{}").expect("write legacy json");

    (0..25).for_each(|i| {
        let status = if i == 24 { "running" } else { "completed" };
        let ts = format!("2026-12-06T00:00:{i:02}Z");
        save_job_record_with_conn(&mut conn, &make_job(&format!("job_{i:02}"), status, &ts))
            .expect("seed job");
    });

    cleanup_stale_import_jobs_with_conn(&mut conn, &images_dir, &legacy_jobs_dir)
        .expect("cleanup succeeds");

    let remaining_count: i64 = import_job::table
        .count()
        .get_result(&mut conn)
        .expect("count jobs");
    assert_eq!(remaining_count, MAX_JOB_HISTORY_RETENTION as i64);

    let interrupted = load_job_record_with_conn(&mut conn, "job_24")
        .expect("load interrupted")
        .expect("job_24 exists");
    assert_eq!(interrupted.status, "interrupted");

    assert!(
        load_job_record_with_conn(&mut conn, "job_00")
            .expect("load oldest")
            .is_none(),
        "oldest job beyond retention must be pruned"
    );
    assert!(!staging_dir.exists(), ".staging_* must be removed");
    assert!(!legacy_jobs_dir.exists(), "legacy .jobs/ must be removed");
}
