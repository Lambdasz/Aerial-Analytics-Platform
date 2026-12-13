use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::fixtures::make_bundle;
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::parsing_and_guards::{
    kill_target, parse_progress_line, should_emit_progress,
};
use crate::plugin_manager::executor::types_and_gating::{
    build_execution_payload, extract_execution_target, resolve_completion_outcome,
    resolve_effective_parameters, CompletionEvent, JobProgress, JobStatusDto, KillTarget,
    StartJobRequestDto,
};
use crate::plugin_manager::models::StandardJobResultDto;
use crate::plugin_manager::registry::PluginRegistry;

mod kill_guard_tests {
    use super::{kill_target, KillTarget};

    #[test]
    fn refuses_reserved_and_own_pids() {
        assert_eq!(
            kill_target(0, Some(0), 4242),
            KillTarget::Refuse("reserved pid")
        );
        assert_eq!(
            kill_target(1, Some(1), 4242),
            KillTarget::Refuse("reserved pid")
        );
        assert_eq!(
            kill_target(4242, Some(4242), 4242),
            KillTarget::Refuse("would signal the app itself")
        );
    }

    #[test]
    fn signals_group_only_when_child_is_leader() {
        assert_eq!(kill_target(1234, Some(1234), 4242), KillTarget::Group);
        assert_eq!(kill_target(1234, Some(77), 4242), KillTarget::Process);
        assert_eq!(kill_target(1234, None, 4242), KillTarget::Process);
    }
}

#[test]
fn test_parse_progress_line_accepts_flow_yaml_and_json_rejects_broken() {
    let flow_yaml = r#"PROGRESS: {job_id: "exec_1", percent: 45, stage: "eval"}"#;
    let p_yaml = parse_progress_line(flow_yaml).expect("flow-YAML progress should parse");
    assert_eq!(p_yaml.job_id, "exec_1");
    assert_eq!(p_yaml.percent, 45);
    assert_eq!(p_yaml.stage, "eval");

    let json_line = r#"PROGRESS: {"job_id":"exec_1","percent":45,"stage":"eval"}"#;
    let p_json = parse_progress_line(json_line).expect("JSON progress should parse");
    assert_eq!(p_json.job_id, "exec_1");
    assert_eq!(p_json.percent, 45);
    assert_eq!(p_json.stage, "eval");

    assert!(parse_progress_line("PROGRESS: {broken").is_none());
}

#[test]
fn test_parse_progress_line_lowercase() {
    let line = r#"progress: {"job_id":"exec_20260916_abc","percent":60,"stage":"masking"}"#;
    let result = parse_progress_line(line);
    assert!(result.is_some());
    let p = result.unwrap();
    assert_eq!(p.percent, 60);
    assert_eq!(p.stage, "masking");
}

#[test]
fn test_parse_progress_line_non_progress() {
    let line = "INFO: Loading image from /tmp/drone_001.jpg";
    assert!(parse_progress_line(line).is_none());
}

#[test]
fn test_parse_progress_line_malformed_json() {
    let line = "PROGRESS: {broken json}";
    assert!(parse_progress_line(line).is_none());
}

#[test]
fn test_should_emit_progress_first_update_always_emits() {
    let next = JobProgress {
        job_id: "exec_test".to_string(),
        percent: 10,
        stage: "preprocessing".to_string(),
    };
    assert!(should_emit_progress(
        None,
        &next,
        Instant::now(),
        Duration::from_millis(200)
    ));
}

#[test]
fn test_should_emit_progress_suppresses_duplicate_within_interval() {
    let last_at = Instant::now();
    let same = JobProgress {
        job_id: "exec_test".to_string(),
        percent: 45,
        stage: "evaluating".to_string(),
    };
    let now = last_at; // zero elapsed time, well within the interval
    assert!(!should_emit_progress(
        Some((45, "evaluating", last_at)),
        &same,
        now,
        Duration::from_millis(200)
    ));
}

#[test]
fn test_should_emit_progress_emits_on_changed_stage_even_within_interval() {
    let last_at = Instant::now();
    let changed = JobProgress {
        job_id: "exec_test".to_string(),
        percent: 46,
        stage: "saving_mask".to_string(),
    };
    assert!(should_emit_progress(
        Some((45, "evaluating", last_at)),
        &changed,
        last_at,
        Duration::from_millis(200)
    ));
}

#[test]
fn test_should_emit_progress_emits_after_interval_elapses_even_if_unchanged() {
    let last_at = Instant::now();
    let same = JobProgress {
        job_id: "exec_test".to_string(),
        percent: 45,
        stage: "evaluating".to_string(),
    };
    let later = last_at + Duration::from_millis(250);
    assert!(should_emit_progress(
        Some((45, "evaluating", last_at)),
        &same,
        later,
        Duration::from_millis(200)
    ));
}

#[test]
fn test_build_execution_payload_conforms_to_schema() {
    let req = StartJobRequestDto {
        plugin_id: "rgb-vegetation-exg".to_string(),
        session_id: Some("session_001".to_string()),
        target_image_path: "/data/images/drone_01.jpg".to_string(),
        mime_type: "image/jpeg".to_string(),
        aoi: None,
        parameters: HashMap::from([("threshold".to_string(), serde_json::json!(0.35))]),
        metadata: Some(serde_json::json!({ "resolution": [4000, 3000] })),
    };
    let output_dir = Path::new("/tmp/test_output");
    let payload = build_execution_payload("exec_test_123", output_dir, &req).unwrap();

    assert_eq!(payload.execution_id, "exec_test_123");
    assert_eq!(payload.session_id, Some("session_001".to_string()));
    assert_eq!(payload.target.granularity, "single_image");
    assert_eq!(payload.target.image_path, "/data/images/drone_01.jpg");
    assert_eq!(payload.target.mime_type, "image/jpeg");
    assert_eq!(
        payload.target.metadata,
        Some(serde_json::json!({ "resolution": [4000, 3000] }))
    );
    assert_eq!(
        payload.parameters.get("threshold"),
        Some(&serde_json::json!(0.35))
    );
}

#[test]
fn test_execution_gating_unregistered_plugin_rejected() {
    let registry = PluginRegistry::new();
    let err = extract_execution_target("nonexistent-plugin", &registry).unwrap_err();
    assert_eq!(err.code(), "PLUGIN_UNAVAILABLE");
}

#[test]
fn test_execution_gating_disabled_plugin_rejected() {
    let mut registry = PluginRegistry::new();
    registry.register(make_bundle("disabled-plugin", false, None));

    let err = extract_execution_target("disabled-plugin", &registry).unwrap_err();
    assert_eq!(err.code(), "PLUGIN_UNAVAILABLE");
}

#[test]
fn test_execution_gating_enabled_plugin_accepted() {
    let mut registry = PluginRegistry::new();
    registry.register(make_bundle("enabled-plugin", true, None));

    let res = extract_execution_target("enabled-plugin", &registry);
    assert!(res.is_ok());
}

#[test]
fn test_extract_execution_target_returns_defaults_and_custom_timeout() {
    let mut registry = PluginRegistry::new();
    registry.register(make_bundle("default-timeout", true, None));
    registry.register(make_bundle("custom-timeout", true, Some(180)));

    let default_target = extract_execution_target("default-timeout", &registry).unwrap();
    assert_eq!(default_target.plugin_dir, PathBuf::from("/mock/test"));
    assert_eq!(default_target.entrypoint, "main.py");
    assert_eq!(default_target.runtime_type, "python");
    assert_eq!(default_target.timeout_seconds, 60);

    let custom_target = extract_execution_target("custom-timeout", &registry).unwrap();
    assert_eq!(custom_target.timeout_seconds, 180);
}

#[test]
fn test_job_status_is_terminal_only_after_the_job_ends() {
    assert!(!JobStatusDto::Queued.is_terminal());
    assert!(!JobStatusDto::Running {
        progress_pct: 10,
        stage: "x".to_string()
    }
    .is_terminal());
    assert!(JobStatusDto::Completed {
        execution_time_ms: 1
    }
    .is_terminal());
    assert!(JobStatusDto::Failed {
        error: "e".to_string()
    }
    .is_terminal());
    assert!(JobStatusDto::Aborted.is_terminal());
}

fn result_dto(status: &str, error: Option<&str>) -> StandardJobResultDto {
    StandardJobResultDto {
        job_id: "exec_1".to_string(),
        execution_time_ms: 42,
        status: status.to_string(),
        metrics: HashMap::new(),
        artifacts: HashMap::new(),
        error: error.map(str::to_string),
    }
}

#[test]
fn test_completion_outcome_success_is_completed_with_result() {
    let outcome = resolve_completion_outcome("exec_1", Ok(result_dto("success", None)));
    assert!(matches!(
        outcome.status,
        JobStatusDto::Completed {
            execution_time_ms: 42
        }
    ));
    assert!(outcome.result.is_some());
    assert!(matches!(outcome.event, CompletionEvent::Result(_)));
}

#[test]
fn test_completion_outcome_reported_failure_keeps_result_and_message() {
    let with_msg = resolve_completion_outcome("exec_1", Ok(result_dto("failure", Some("boom"))));
    assert!(matches!(&with_msg.status, JobStatusDto::Failed { error } if error == "boom"));
    assert!(with_msg.result.is_some());

    let without_msg = resolve_completion_outcome("exec_1", Ok(result_dto("failure", None)));
    assert!(matches!(
        &without_msg.status,
        JobStatusDto::Failed { error } if error == "Plugin reported execution failure"
    ));
}

#[test]
fn test_completion_outcome_supervision_error_has_no_result() {
    let err = PluginError::ArtifactMissing("gone".to_string());
    let expected = err.to_string();
    let outcome = resolve_completion_outcome("exec_1", Err(err));
    assert!(matches!(&outcome.status, JobStatusDto::Failed { error } if *error == expected));
    assert!(outcome.result.is_none());
    match outcome.event {
        CompletionEvent::Failure(payload) => {
            assert_eq!(payload["job_id"], "exec_1");
            assert_eq!(payload["status"], "failure");
            assert_eq!(payload["error"], expected);
        }
        CompletionEvent::Result(_) => panic!("expected a failure event"),
    }
}

#[test]
fn test_resolve_effective_parameters_precedence_layers() {
    let schema_array = serde_json::json!([
        { "name": "threshold", "type": "number", "default": 0.1 },
        { "name": "index", "type": "select", "default": "exg" },
        { "name": "grid_size", "type": "number", "default": 4 },
        { "name": "optional_note", "type": "string", "default": null }
    ]);
    let custom_defaults = serde_json::json!({
        "threshold": 0.25,
        "index": "vari"
    });
    let overrides = HashMap::from([
        ("index".to_string(), serde_json::json!("exr")),
        ("extra_flag".to_string(), serde_json::json!(true)),
    ]);

    let resolved = resolve_effective_parameters(&schema_array, &custom_defaults, &overrides);

    assert_eq!(resolved.get("threshold"), Some(&serde_json::json!(0.25)));
    assert_eq!(resolved.get("index"), Some(&serde_json::json!("exr")));
    assert_eq!(resolved.get("grid_size"), Some(&serde_json::json!(4)));
    assert_eq!(resolved.get("extra_flag"), Some(&serde_json::json!(true)));
    assert!(!resolved.contains_key("optional_note"));

    // Also supports wrapped `{ parameters: [...] }` schema objects
    let schema_object = serde_json::json!({
        "schema_version": 1,
        "parameters": [
            { "name": "confidence", "type": "number", "default": 0.3 }
        ]
    });
    let resolved_obj =
        resolve_effective_parameters(&schema_object, &serde_json::json!({}), &HashMap::new());
    assert_eq!(
        resolved_obj.get("confidence"),
        Some(&serde_json::json!(0.3))
    );
}
