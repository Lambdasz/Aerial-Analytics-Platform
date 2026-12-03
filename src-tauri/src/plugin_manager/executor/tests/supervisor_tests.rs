use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::process_runner::resolve_executable;
use crate::plugin_manager::executor::supervisor::supervise_execution_with_emitter;
use crate::plugin_manager::executor::{ActiveJobTracker, JobRecord, JobStatusDto};

#[tokio::test]
async fn test_supervise_execution_streams_progress_and_validates_result() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path().join("plugin");
    let out_dir = temp_dir.path().join("out");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    let script = plugin_dir.join("main.py");
    std::fs::write(
        &script,
        r#"
import pathlib, sys, time
out_idx = sys.argv.index("--output") + 1
result_path = pathlib.Path(sys.argv[out_idx])
artifact = result_path.parent / "overlay.png"
artifact.write_bytes(b"png")
print('PROGRESS: {job_id: "exec_sup_1", percent: 40, stage: "inferring"}', flush=True)
time.sleep(0.05)
result_path.write_text(
    "execution_id: exec_sup_1\n"
    "status: success\n"
    "execution_time_ms: 12\n"
    "metrics:\n"
    "  coverage_pct: 88.0\n"
    "artifacts:\n"
    "  overlay:\n"
    "    file_path: overlay.png\n"
    "    format: image/png\n"
)
"#,
    )
    .unwrap();

    let payload_path = temp_dir.path().join("payload.yaml");
    std::fs::write(&payload_path, "{}").unwrap();
    let result_path = out_dir.join("result.yaml");

    let mut cmd = resolve_executable(
        &plugin_dir,
        "main.py",
        "python",
        &payload_path,
        &result_path,
    )
    .unwrap();
    let child = cmd.spawn().unwrap();

    let tracker = std::sync::Arc::new(tokio::sync::RwLock::new(ActiveJobTracker::new()));
    tracker.write().await.jobs.insert(
        "exec_sup_1".to_string(),
        JobRecord {
            job_id: "exec_sup_1".to_string(),
            plugin_id: "p1".to_string(),
            status: JobStatusDto::Queued,
            result: None,
            started_at: "2026-01-01T00:00:00Z".to_string(),
            abort_handle: None,
            child_pid: child.id(),
            output_dir: Some(out_dir.clone()),
        },
    );

    let mut events = Vec::new();
    let dto = supervise_execution_with_emitter(
        child,
        "exec_sup_1".to_string(),
        result_path,
        out_dir,
        10,
        tracker.clone(),
        |progress| events.push(progress.clone()),
    )
    .await
    .unwrap();

    assert_eq!(dto.status, "success");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].percent, 40);
    assert_eq!(events[0].stage, "inferring");

    let guard = tracker.read().await;
    assert!(matches!(
        guard.jobs["exec_sup_1"].status,
        JobStatusDto::Running {
            progress_pct: 40,
            ..
        }
    ));
}

#[tokio::test]
async fn test_supervise_execution_captures_stderr_and_enforces_timeout() {
    let temp_dir = tempfile::tempdir().unwrap();
    let plugin_dir = temp_dir.path().join("plugin");
    let out_dir = temp_dir.path().join("out");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    let fail_script = plugin_dir.join("fail.py");
    std::fs::write(
        &fail_script,
        "import sys\nsys.stderr.write('boom diagnostics\\n')\nsys.exit(3)\n",
    )
    .unwrap();
    let payload_path = temp_dir.path().join("payload.yaml");
    std::fs::write(&payload_path, "{}").unwrap();
    let result_path = out_dir.join("result.yaml");

    let tracker = std::sync::Arc::new(tokio::sync::RwLock::new(ActiveJobTracker::new()));
    let mut fail_cmd = resolve_executable(
        &plugin_dir,
        "fail.py",
        "python",
        &payload_path,
        &result_path,
    )
    .unwrap();
    let fail_child = fail_cmd.spawn().unwrap();
    let fail_err = supervise_execution_with_emitter(
        fail_child,
        "exec_fail".to_string(),
        result_path.clone(),
        out_dir.clone(),
        10,
        tracker.clone(),
        |_| {},
    )
    .await
    .unwrap_err();
    match fail_err {
        PluginError::SpawnFailed(msg) => assert!(msg.contains("boom diagnostics")),
        other => panic!("Expected SpawnFailed with stderr, got {:?}", other),
    }

    let hang_script = plugin_dir.join("hang.py");
    std::fs::write(&hang_script, "import time\ntime.sleep(30)\n").unwrap();
    let mut hang_cmd = resolve_executable(
        &plugin_dir,
        "hang.py",
        "python",
        &payload_path,
        &result_path,
    )
    .unwrap();
    let hang_child = hang_cmd.spawn().unwrap();
    let timeout_err = supervise_execution_with_emitter(
        hang_child,
        "exec_timeout".to_string(),
        result_path,
        out_dir,
        1,
        tracker,
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(matches!(timeout_err, PluginError::Timeout(1)));
}
