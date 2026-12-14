use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use crate::plugin_manager::executor::job_retention::{
    is_job_dir_name, parse_env_retention_days, parse_retention_config_yaml, plan_job_sweep,
    protected_job_dirs, referenced_job_dirs, resolve_retention_settings,
    resolve_startup_sweep_duration, serialize_retention_config_yaml, JobDirEntry,
    LoadedRetentionConfig, JOB_RETENTION, MANUAL_CLEANUP_MIN_AGE,
};
use crate::plugin_manager::executor::job_sweep_io::{
    read_retention_config, remove_planned_dirs, sweep_stale_job_dirs, sweep_startup_job_dirs,
    write_retention_config,
};
use crate::plugin_manager::executor::{RetentionConfigStatus, RetentionPolicy, RetentionSource};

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
fn retention_policy_serde_and_yaml_parser_reject_invalid_inputs() {
    assert_eq!(
        serde_json::to_string(&RetentionPolicy::Days7).unwrap(),
        "\"7_days\""
    );
    assert_eq!(
        serde_json::to_string(&RetentionPolicy::Days30).unwrap(),
        "\"30_days\""
    );
    assert_eq!(
        serde_json::to_string(&RetentionPolicy::Never).unwrap(),
        "\"never\""
    );

    let serialized = serialize_retention_config_yaml(RetentionPolicy::Days30).unwrap();
    assert_eq!(
        parse_retention_config_yaml(&serialized).unwrap(),
        RetentionPolicy::Days30
    );

    // Wrong schema_version
    assert!(parse_retention_config_yaml("schema_version: 2\npolicy: \"7_days\"\n").is_err());
    // Unknown policy value
    assert!(parse_retention_config_yaml("schema_version: 1\npolicy: \"14_days\"\n").is_err());
    // Empty / whitespace YAML
    assert!(parse_retention_config_yaml("").is_err());
    assert!(parse_retention_config_yaml("   \n\t ").is_err());
}

#[test]
fn env_parser_accepts_positive_days_and_ignores_invalid_values() {
    assert_eq!(parse_env_retention_days(None), None);
    assert_eq!(parse_env_retention_days(Some("3")), Some(3));
    assert_eq!(parse_env_retention_days(Some(" 14 ")), Some(14));
    for bad in ["", "0", "-3", "abc", "1.5", "99999999999999999999"] {
        assert_eq!(parse_env_retention_days(Some(bad)), None, "{bad}");
    }

    // Invalid env must be ignored rather than forcing 7 days over saved 30_days / never.
    let saved_30 = LoadedRetentionConfig::Valid(RetentionPolicy::Days30);
    let saved_never = LoadedRetentionConfig::Valid(RetentionPolicy::Never);
    assert_eq!(
        resolve_startup_sweep_duration(&saved_30, Some("invalid")),
        Some(30 * DAY)
    );
    assert_eq!(
        resolve_startup_sweep_duration(&saved_never, Some("0")),
        None
    );

    // Valid env overrides saved policy with its exact day count.
    let settings = resolve_retention_settings(&saved_never, Some("3"));
    assert_eq!(settings.policy, Some(RetentionPolicy::Never));
    assert_eq!(settings.env_days, Some(3));
    assert_eq!(settings.source, RetentionSource::Env);
    assert_eq!(settings.config_status, RetentionConfigStatus::Ok);
    assert_eq!(
        resolve_startup_sweep_duration(&saved_never, Some("3")),
        Some(3 * DAY)
    );
}

#[test]
fn retention_settings_and_startup_duration_cover_missing_valid_and_corrupt() {
    let missing = LoadedRetentionConfig::Missing;
    let missing_dto = resolve_retention_settings(&missing, None);
    assert_eq!(missing_dto.policy, Some(RetentionPolicy::Days7));
    assert_eq!(missing_dto.source, RetentionSource::Default);
    assert_eq!(missing_dto.config_status, RetentionConfigStatus::Missing);
    assert_eq!(
        resolve_startup_sweep_duration(&missing, None),
        Some(7 * DAY)
    );

    let corrupt = LoadedRetentionConfig::Corrupt("bad yaml".to_string());
    let corrupt_dto = resolve_retention_settings(&corrupt, None);
    assert_eq!(corrupt_dto.policy, None);
    assert_eq!(corrupt_dto.source, RetentionSource::Paused);
    assert_eq!(corrupt_dto.config_status, RetentionConfigStatus::Corrupt);
    assert_eq!(resolve_startup_sweep_duration(&corrupt, None), None);

    let corrupt_env_dto = resolve_retention_settings(&corrupt, Some("5"));
    assert_eq!(corrupt_env_dto.policy, None);
    assert_eq!(corrupt_env_dto.env_days, Some(5));
    assert_eq!(corrupt_env_dto.source, RetentionSource::Env);
    assert_eq!(
        corrupt_env_dto.config_status,
        RetentionConfigStatus::Corrupt
    );
    assert_eq!(
        resolve_startup_sweep_duration(&corrupt, Some("5")),
        Some(5 * DAY)
    );
}

#[test]
fn uninitialized_config_path_does_not_touch_temp_and_corrupt_file_recovers() {
    assert_eq!(read_retention_config(None), LoadedRetentionConfig::Missing);
    let err = write_retention_config(None, RetentionPolicy::Days30).unwrap_err();
    assert_eq!(err.code, "STATE_ERROR");

    let root = tempfile::tempdir().unwrap();
    let cfg = root.path().join("run_retention.yaml");
    let run_dir = root.path().join("runs").join("exec_20261101_old_1");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(&cfg, "not: [valid").unwrap();

    let store = crate::plugin_manager::result_store::ResultStore::in_memory();
    // Corrupt config without env must pause startup sweep and leave run folders untouched.
    assert_eq!(
        sweep_startup_job_dirs(&store, &[root.path().join("runs")], Some(&cfg), None,),
        0
    );
    assert!(run_dir.exists());

    // Saving a policy overwrites and recovers the corrupt file.
    write_retention_config(Some(&cfg), RetentionPolicy::Never).unwrap();
    assert_eq!(
        read_retention_config(Some(&cfg)),
        LoadedRetentionConfig::Valid(RetentionPolicy::Never)
    );
}

#[test]
fn protected_job_dirs_and_age_boundaries_cover_manual_cleanup() {
    let artifacts = vec![json!({
        "mask": {"file_path": "/runs/exec_20261201_db_1/out/mask.png"}
    })];
    let tracker_dirs = vec![PathBuf::from("/runs/exec_20261202_completed_1")];
    let protected = protected_job_dirs(&artifacts, &tracker_dirs);

    let entries = vec![
        entry("/runs/exec_20261201_db_1", 40 * DAY),
        entry("/runs/exec_20261202_completed_1", 40 * DAY),
        entry("/runs/exec_20261203_too_new_1", Duration::from_secs(14)),
        entry("/runs/exec_20261203_eligible_1", MANUAL_CLEANUP_MIN_AGE),
        entry("/runs/exec_20261203_day7_edge_1", 7 * DAY),
        entry("/runs/exec_20261203_day30_edge_1", 30 * DAY),
    ];

    assert_eq!(
        plan_job_sweep(&entries, &protected, MANUAL_CLEANUP_MIN_AGE),
        vec![
            PathBuf::from("/runs/exec_20261203_eligible_1"),
            PathBuf::from("/runs/exec_20261203_day7_edge_1"),
            PathBuf::from("/runs/exec_20261203_day30_edge_1"),
        ]
    );
    assert_eq!(
        plan_job_sweep(&entries, &protected, 30 * DAY),
        vec![PathBuf::from("/runs/exec_20261203_day30_edge_1")]
    );
}

#[test]
fn remove_planned_dirs_skips_missing_paths_without_counting_failures() {
    let root = tempfile::tempdir().unwrap();
    let existing = root.path().join("exec_20261101_gone_1");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("mask.png"), b"123456").unwrap();
    let already_gone = root.path().join("exec_20261101_missing_2");

    let report = remove_planned_dirs(&[existing.clone(), already_gone]);
    assert_eq!(report.removed_count, 1);
    assert_eq!(report.freed_bytes, 6);
    assert_eq!(report.failed_count, 0);
    assert!(!existing.exists());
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
