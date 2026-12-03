use std::path::{Path, PathBuf};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::parsing_and_guards::parse_result_yaml;

#[test]
fn test_parse_result_yaml_valid_null_error_relative_artifact_and_invalid_syntax() {
    let out_dir = Path::new("/tmp/sandbox/exec_1");
    let result_path = out_dir.join("result.yaml");
    let abs_overlay = PathBuf::from("/tmp/sandbox/exec_1/sub/overlay.geojson");
    let abs_overlay_str = abs_overlay.to_string_lossy().into_owned();

    let raw_tilde = format!(
        "execution_id: exec_1\n\
status: success\n\
execution_time_ms: 245\n\
metrics:\n  coverage_pct: 68.4\n  tree_count: 42\n\
artifacts:\n  mask:\n    file_path: mask.png\n    format: image/png\n    bounds: [116.85, -1.24, 116.86, -1.23]\n  overlay:\n    file_path: {abs_overlay_str}\n    format: application/geo+json\n    bounds: [116.85, \"bad_coord\", -1.23]\n\
error: ~\n"
    );

    let parsed = parse_result_yaml(&raw_tilde, &result_path, out_dir).unwrap();
    assert_eq!(parsed.job_id, "exec_1");
    assert_eq!(parsed.status, "success");
    assert_eq!(parsed.execution_time_ms, 245);
    assert_eq!(parsed.error, None);
    assert_eq!(
        parsed.metrics.get("coverage_pct"),
        Some(&serde_json::json!(68.4))
    );
    assert_eq!(
        parsed.metrics.get("tree_count"),
        Some(&serde_json::json!(42))
    );
    assert_eq!(parsed.artifacts.len(), 2);

    let mask = parsed.artifacts.get("mask").unwrap();
    assert_eq!(
        mask.file_path,
        out_dir.join("mask.png").to_string_lossy().as_ref()
    );
    assert_eq!(mask.format, "image/png");
    assert_eq!(mask.bounds, Some(vec![116.85, -1.24, 116.86, -1.23]));

    let overlay = parsed.artifacts.get("overlay").unwrap();
    assert_eq!(overlay.file_path, abs_overlay.to_string_lossy().as_ref());
    assert_eq!(overlay.format, "application/geo+json");
    assert_eq!(overlay.bounds, Some(vec![116.85, -1.23]));

    let raw_null = "execution_id: exec_2\nstatus: success\nexecution_time_ms: 10\nmetrics: {}\nartifacts: {}\nerror: null\n";
    let parsed_null = parse_result_yaml(raw_null, &result_path, out_dir).unwrap();
    assert_eq!(parsed_null.error, None);

    for bad in ["", "   \n", "1: integer_key", "{not valid yaml"] {
        let err = parse_result_yaml(bad, &result_path, out_dir).unwrap_err();
        assert!(
            matches!(err, PluginError::Serialization(_)),
            "expected Serialization error for {:?}, got {:?}",
            bad,
            err
        );
    }
}

#[test]
fn test_parse_result_yaml_missing_optional_fields_use_defaults() {
    let out_dir = Path::new("/tmp/sandbox/exec_defaults");
    let result_path = out_dir.join("result.yaml");
    let raw = "error: partial output\n";

    let parsed = parse_result_yaml(raw, &result_path, out_dir).unwrap();
    assert_eq!(parsed.job_id, "");
    assert_eq!(parsed.status, "failure");
    assert_eq!(parsed.execution_time_ms, 0);
    assert!(parsed.metrics.is_empty());
    assert!(parsed.artifacts.is_empty());
    assert_eq!(parsed.error, Some("partial output".to_string()));
}
