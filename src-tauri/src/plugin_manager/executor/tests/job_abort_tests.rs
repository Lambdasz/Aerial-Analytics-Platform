use std::collections::HashMap;

use super::fixtures::{mock_plugin_bundle, test_app_state};
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::executor::{
    abort_plugin_job_internal, get_job_result_internal, get_job_status_internal,
    start_plugin_job_internal, JobRecord, JobStatusDto, StartJobRequestDto,
};
use crate::plugin_manager::models::StandardJobResultDto;
use crate::plugin_manager::registry::PluginRegistry;

#[tokio::test]
async fn test_abort_plugin_job_internal_missing_finished_and_running_cleanup() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path().join("plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(plugin_dir.join("main.py"), "import time\ntime.sleep(30)\n").unwrap();

    let image_path = temp_dir.path().join("img.jpg");
    std::fs::write(&image_path, b"jpg").unwrap();

    let mut registry = PluginRegistry::new();
    registry.register(mock_plugin_bundle(
        "sleep-plugin",
        plugin_dir,
        "python",
        "main.py",
        true,
        30,
    ));

    let state = test_app_state(registry, rusqlite::Connection::open_in_memory().unwrap());
    let store = SessionStore::new(temp_dir.path().join("unused.db"));

    let missing_err = abort_plugin_job_internal("nonexistent-job", &state)
        .await
        .unwrap_err();
    assert_eq!(missing_err.code, "JOB_NOT_FOUND");

    // A finished job is left alone: its folder may hold artifacts that a stored
    // result references, and its status must not be overwritten.
    let finished_dir = temp_dir.path().join("finished_out");
    std::fs::create_dir_all(&finished_dir).unwrap();
    state.jobs.write().await.jobs.insert(
        "finished-job".to_string(),
        JobRecord {
            job_id: "finished-job".to_string(),
            plugin_id: "sleep-plugin".to_string(),
            status: JobStatusDto::Completed {
                execution_time_ms: 10,
            },
            result: None,
            started_at: "2026-01-01T00:00:00Z".to_string(),
            abort_handle: None,
            child_pid: Some(999_999),
            output_dir: Some(finished_dir.clone()),
        },
    );
    abort_plugin_job_internal("finished-job", &state)
        .await
        .unwrap();
    assert!(finished_dir.exists());
    {
        let guard = state.jobs.read().await;
        let rec = &guard.jobs["finished-job"];
        assert!(matches!(rec.status, JobStatusDto::Completed { .. }));
    }

    // Running live subprocess gets killed and its sandbox dir gets removed
    let handle = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "sleep-plugin".to_string(),
            session_id: None,
            target_image_path: image_path.to_string_lossy().into_owned(),
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: Some(serde_json::json!({})),
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap();

    let live_dir = {
        let guard = state.jobs.read().await;
        let rec = &guard.jobs[&handle.job_id];
        assert!(rec.child_pid.is_some());
        rec.output_dir.clone().unwrap()
    };
    assert!(live_dir.exists());

    abort_plugin_job_internal(&handle.job_id, &state)
        .await
        .unwrap();
    assert!(!live_dir.exists());
    let guard = state.jobs.read().await;
    let rec = &guard.jobs[&handle.job_id];
    assert!(matches!(rec.status, JobStatusDto::Aborted));
    assert_eq!(rec.child_pid, None);
}

#[tokio::test]
async fn test_start_plugin_job_missing_entrypoint_and_fast_exit_no_race() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path().join("plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    // Missing entrypoint triggers resolve_executable failure and cleans up jobs map
    let image_path = temp_dir.path().join("img.jpg");
    std::fs::write(&image_path, b"jpg").unwrap();
    let image_str = image_path.to_string_lossy().into_owned();

    let mut registry = PluginRegistry::new();
    registry.register(mock_plugin_bundle(
        "broken-plugin",
        plugin_dir.clone(),
        "python",
        "nonexistent.py",
        true,
        10,
    ));

    // Fast-exiting script finishes immediately to stress-test job registration ordering
    std::fs::write(
        plugin_dir.join("fast.py"),
        "import sys\nsys.stderr.write('fast fail\\n')\nsys.exit(1)\n",
    )
    .unwrap();
    registry.register(mock_plugin_bundle(
        "fast-plugin",
        plugin_dir,
        "python",
        "fast.py",
        true,
        10,
    ));

    let state = test_app_state(registry, rusqlite::Connection::open_in_memory().unwrap());
    let store = SessionStore::new(temp_dir.path().join("unused.db"));

    let missing_err = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "broken-plugin".to_string(),
            session_id: None,
            target_image_path: image_str.clone(),
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: Some(serde_json::json!({})),
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap_err();
    assert_eq!(missing_err.code, "SPAWN_FAILED");
    assert!(state.jobs.read().await.jobs.is_empty());

    let handle = start_plugin_job_internal(
        StartJobRequestDto {
            plugin_id: "fast-plugin".to_string(),
            session_id: None,
            target_image_path: image_str,
            mime_type: "image/jpeg".to_string(),
            aoi: None,
            metadata: Some(serde_json::json!({})),
            parameters: HashMap::new(),
        },
        None,
        &state,
        &store,
    )
    .await
    .unwrap();

    let mut reached_failed = false;
    let mut output_dir_to_clean = None;
    for _ in 0..50 {
        {
            let guard = state.jobs.read().await;
            let rec = &guard.jobs[&handle.job_id];
            output_dir_to_clean = rec.output_dir.clone();
            if matches!(rec.status, JobStatusDto::Failed { .. }) {
                reached_failed = true;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    if let Some(dir) = output_dir_to_clean {
        let _ = std::fs::remove_dir_all(dir);
    }

    assert!(
        reached_failed,
        "fast-exiting plugin must transition to Failed rather than remaining stuck in Running"
    );
}

#[tokio::test]
async fn test_get_job_status_and_result_internal_states() {
    let state = test_app_state(
        PluginRegistry::new(),
        rusqlite::Connection::open_in_memory().unwrap(),
    );

    let missing_status = get_job_status_internal("missing", &state)
        .await
        .unwrap_err();
    assert_eq!(missing_status.code(), "JOB_NOT_FOUND");
    let missing_res = get_job_result_internal("missing", &state)
        .await
        .unwrap_err();
    assert_eq!(missing_res.code, "JOB_NOT_FOUND");

    {
        let mut tracker = state.jobs.write().await;
        tracker.jobs.insert(
            "running-job".to_string(),
            JobRecord {
                job_id: "running-job".to_string(),
                plugin_id: "p".to_string(),
                status: JobStatusDto::Running {
                    progress_pct: 50,
                    stage: "eval".to_string(),
                },
                result: None,
                started_at: "2026-01-01T00:00:00Z".to_string(),
                abort_handle: None,
                child_pid: None,
                output_dir: None,
            },
        );
        tracker.jobs.insert(
            "empty-complete".to_string(),
            JobRecord {
                job_id: "empty-complete".to_string(),
                plugin_id: "p".to_string(),
                status: JobStatusDto::Completed {
                    execution_time_ms: 10,
                },
                result: None,
                started_at: "2026-01-01T00:00:00Z".to_string(),
                abort_handle: None,
                child_pid: None,
                output_dir: None,
            },
        );
        tracker.jobs.insert(
            "ok-complete".to_string(),
            JobRecord {
                job_id: "ok-complete".to_string(),
                plugin_id: "p".to_string(),
                status: JobStatusDto::Completed {
                    execution_time_ms: 25,
                },
                result: Some(StandardJobResultDto {
                    job_id: "ok-complete".to_string(),
                    execution_time_ms: 25,
                    status: "success".to_string(),
                    metrics: HashMap::new(),
                    artifacts: HashMap::new(),
                    error: None,
                }),
                started_at: "2026-01-01T00:00:00Z".to_string(),
                abort_handle: None,
                child_pid: None,
                output_dir: None,
            },
        );
    }

    assert!(matches!(
        get_job_status_internal("running-job", &state)
            .await
            .unwrap(),
        JobStatusDto::Running {
            progress_pct: 50,
            ..
        }
    ));
    let not_completed = get_job_result_internal("running-job", &state)
        .await
        .unwrap_err();
    assert_eq!(not_completed.code, "JOB_NOT_COMPLETED");

    let missing_result = get_job_result_internal("empty-complete", &state)
        .await
        .unwrap_err();
    assert_eq!(missing_result.code, "RESULT_MISSING");

    let ok_result = get_job_result_internal("ok-complete", &state)
        .await
        .unwrap();
    assert_eq!(ok_result.job_id, "ok-complete");
    assert_eq!(ok_result.execution_time_ms, 25);
}
