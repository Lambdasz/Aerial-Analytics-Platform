use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use crate::plugin_manager::executor::job_retention::{
    is_job_dir_name, plan_job_sweep, referenced_job_dirs, retention_from_setting, JobDirEntry,
    JOB_RETENTION,
};
use crate::plugin_manager::executor::job_sweep_io::sweep_stale_job_dirs;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn entry(path: &str, age: Duration) -> JobDirEntry {
    JobDirEntry {
        path: PathBuf::from(path),
        age,
    }
}

#[test]
fn recognises_only_executor_run_folders() {
    assert!(is_job_dir_name("exec_20261203_587755e1_9QHD9y"));
    assert!(!is_job_dir_name("exec_2026120_x"));
    assert!(!is_job_dir_name("exec_20261203"));
    assert!(!is_job_dir_name("exec_abcdefgh_x"));
    assert!(!is_job_dir_name("library"));
    assert!(!is_job_dir_name("systemd-private-x"));
}

#[test]
fn referenced_dirs_are_artifact_parents() {
    let artifacts = vec![
        json!({"mask": {"file_path": "/runs/exec_20261203_a_1/mask.png", "format": "image/png"},
               "zones": {"file_path": "/runs/exec_20261203_a_1/z.geojson"}}),
        json!({"overlay": {"file_path": "/runs/exec_20261204_b_2/o.png"}}),
        json!({"bad": {"format": "image/png"}}),
        json!("not an object"),
    ];
    let dirs = referenced_job_dirs(&artifacts);
    assert_eq!(
        dirs,
        HashSet::from([
            PathBuf::from("/runs/exec_20261203_a_1"),
            PathBuf::from("/runs/exec_20261204_b_2"),
        ])
    );
}

#[test]
fn an_artifact_in_a_subfolder_protects_its_whole_run_folder() {
    let artifacts = vec![json!({
        "mask": {"file_path": "/runs/exec_20261203_a_1/out/mask.png"},
        "zones": {"file_path": "/runs/exec_20261203_a_1/out/deep/z.geojson"},
    })];
    assert_eq!(
        referenced_job_dirs(&artifacts),
        HashSet::from([PathBuf::from("/runs/exec_20261203_a_1")])
    );
}

#[test]
fn plan_keeps_an_old_run_folder_whose_artifact_sits_in_a_subfolder() {
    let referenced = referenced_job_dirs(&[json!({
        "mask": {"file_path": "/runs/exec_20261101_kept_1/out/mask.png"},
    })]);
    let entries = vec![
        entry("/runs/exec_20261101_kept_1", 30 * DAY),
        entry("/runs/exec_20261101_old_1", 30 * DAY),
    ];
    assert_eq!(
        plan_job_sweep(&entries, &referenced, JOB_RETENTION),
        vec![PathBuf::from("/runs/exec_20261101_old_1")]
    );
}

#[test]
fn plan_keeps_recent_referenced_and_foreign_folders() {
    let referenced = HashSet::from([PathBuf::from("/runs/exec_20261101_kept_1")]);
    let entries = vec![
        entry("/runs/exec_20261101_old_1", 30 * DAY),
        entry("/runs/exec_20261101_kept_1", 30 * DAY),
        entry("/runs/exec_20261203_new_1", DAY),
        entry("/runs/other_folder", 30 * DAY),
        entry("/runs/exec_20261126_edge_1", JOB_RETENTION),
    ];
    assert_eq!(
        plan_job_sweep(&entries, &referenced, JOB_RETENTION),
        vec![
            PathBuf::from("/runs/exec_20261101_old_1"),
            PathBuf::from("/runs/exec_20261126_edge_1"),
        ]
    );
}

#[test]
fn sweep_removes_only_unreferenced_old_run_folders() {
    let root = tempfile::tempdir().unwrap();
    let unreferenced = root.path().join("exec_20261101_gone_1");
    let referenced = root.path().join("exec_20261101_kept_1");
    let foreign = root.path().join("keep_me");
    for dir in [&unreferenced, &referenced, &foreign] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
    }

    let store = crate::plugin_manager::result_store::ResultStore::in_memory();
    store
        .upsert_result(
            "img-1",
            None,
            "plugin-a",
            Some("exec_20261101_kept"),
            &json!({}),
            &json!({"mask": {"file_path": referenced.join("a.png").display().to_string(),
                             "format": "image/png"}}),
        )
        .unwrap();

    // Zero retention: everything unreferenced counts as stale.
    let removed = sweep_stale_job_dirs(&store, &[root.path().to_path_buf()], Duration::ZERO);
    assert_eq!(removed, 1);
    assert!(!unreferenced.exists());
    assert!(referenced.exists());
    assert!(foreign.exists());

    // The default retention keeps a folder modified just now.
    let fresh = root.path().join("exec_20261204_fresh_1");
    std::fs::create_dir_all(&fresh).unwrap();
    assert_eq!(
        sweep_stale_job_dirs(&store, &[root.path().to_path_buf()], JOB_RETENTION),
        0
    );
    assert!(fresh.exists());
}

#[test]
fn retention_setting_overrides_only_with_a_valid_number_of_days() {
    assert_eq!(retention_from_setting(None), JOB_RETENTION);
    assert_eq!(retention_from_setting(Some("30")), 30 * DAY);
    assert_eq!(retention_from_setting(Some(" 14 ")), 14 * DAY);
    // Anything unusable falls back, never to "delete everything".
    for bad in ["", "0", "-3", "abc", "1.5", "99999999999999999999"] {
        assert_eq!(retention_from_setting(Some(bad)), JOB_RETENTION, "{bad}");
    }
}

#[test]
fn a_referenced_folder_survives_however_old_it_is() {
    let referenced = HashSet::from([PathBuf::from("/runs/exec_20250101_kept_1")]);
    let entries = vec![
        entry("/runs/exec_20250101_kept_1", 400 * DAY),
        entry("/runs/exec_20250101_gone_1", 400 * DAY),
    ];
    assert_eq!(
        plan_job_sweep(&entries, &referenced, JOB_RETENTION),
        vec![PathBuf::from("/runs/exec_20250101_gone_1")]
    );
}
