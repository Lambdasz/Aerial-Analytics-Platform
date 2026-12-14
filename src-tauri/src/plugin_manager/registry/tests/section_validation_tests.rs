use std::path::PathBuf;

use super::super::discovery_core::assemble_plugin_bundle;
use super::super::section_validators::{
    validate_inputs_value, validate_outputs_value, validate_parameters_value,
};
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{InputsSpec, PluginManifest, PluginMetadata, PluginRuntime};

#[test]
fn test_validate_parameters_value_accepts_list_and_object_rejects_invalid() {
    let bare_list = serde_json::json!([
        { "name": "x", "label": "X", "type": "number", "default": 1 }
    ]);
    assert!(validate_parameters_value(&bare_list, "plugin.yaml").is_ok());

    let wrapped_obj = serde_json::json!({
        "parameters": [
            { "name": "x", "label": "X", "type": "number", "default": 1 }
        ]
    });
    assert!(validate_parameters_value(&wrapped_obj, "plugin.yaml").is_ok());

    let non_array = serde_json::json!({ "parameters": "not-an-array" });
    match validate_parameters_value(&non_array, "plugin.yaml").unwrap_err() {
        PluginError::SubcontractInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected SubcontractInvalid, got {:?}", other),
    }

    let bad_name = serde_json::json!([
        { "name": "Bad-Name", "label": "X", "type": "number", "default": 1 }
    ]);
    match validate_parameters_value(&bad_name, "plugin.yaml").unwrap_err() {
        PluginError::SubcontractInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected SubcontractInvalid, got {:?}", other),
    }
}

#[test]
fn test_validate_inputs_value_pure() {
    let valid = serde_json::json!({
        "granularity": "single_image",
        "supported_mime_types": ["image/jpeg", "image/png"]
    });
    let spec = validate_inputs_value(&valid, "plugin.yaml").expect("valid inputs");
    assert_eq!(spec.granularity, "single_image");
    assert_eq!(spec.supported_mime_types.len(), 2);

    let err_empty = validate_inputs_value(
        &serde_json::json!({"granularity": "single_image", "supported_mime_types": []}),
        "plugin.yaml",
    )
    .unwrap_err();
    assert!(matches!(err_empty, PluginError::SubcontractInvalid { .. }));

    let err_gran = validate_inputs_value(
        &serde_json::json!({"granularity": "world_scale", "supported_mime_types": ["image/jpeg"]}),
        "plugin.yaml",
    )
    .unwrap_err();
    assert!(matches!(err_gran, PluginError::SubcontractInvalid { .. }));

    let err_mime = validate_inputs_value(
        &serde_json::json!({"granularity": "single_image", "supported_mime_types": ["video/mp4"]}),
        "plugin.yaml",
    )
    .unwrap_err();
    assert!(matches!(err_mime, PluginError::SubcontractInvalid { .. }));
}

#[test]
fn test_validate_outputs_value_pure() {
    let valid = serde_json::json!({
        "metrics": [
            {"key": "green_pct", "type": "float"},
            {"key": "tree_count", "type": "integer"}
        ],
        "artifacts": []
    });
    assert!(validate_outputs_value(&valid, "plugin.yaml").is_ok());

    let err_arr =
        validate_outputs_value(&serde_json::json!(["not", "an", "object"]), "plugin.yaml")
            .unwrap_err();
    assert!(matches!(err_arr, PluginError::SubcontractInvalid { .. }));

    let err_metric_type = validate_outputs_value(
        &serde_json::json!({"metrics": [{"key": "score", "type": "complex_number"}]}),
        "plugin.yaml",
    )
    .unwrap_err();
    assert!(matches!(
        err_metric_type,
        PluginError::SubcontractInvalid { .. }
    ));
}

#[test]
fn test_assemble_plugin_bundle_pure() {
    let manifest = PluginManifest {
        schema: None,
        manifest_version: 1,
        metadata: PluginMetadata {
            id: "pure-test".to_string(),
            name: "Pure Test".to_string(),
            version: "1.0.0".to_string(),
            author: None,
            license: None,
            description: "Test description".to_string(),
            category: None,
            tags: vec![],
            min_core_version: None,
        },
        runtime: PluginRuntime {
            runtime_type: "python".to_string(),
            entrypoint: "main.py".to_string(),
            min_python_version: None,
            dependencies_file: None,
            healthcheck_flag: None,
        },
        execution: None,
        assets: Vec::new(),
        consumes: Vec::new(),
    };

    let inputs_spec = InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec!["image/jpeg".to_string()],
        requires_metadata: vec![],
        optional_metadata: vec![],
        supports_aoi: false,
        aoi_format: None,
    };

    let bundle = assemble_plugin_bundle(
        PathBuf::from("/path/to/plugin"),
        manifest,
        inputs_spec,
        serde_json::json!({}),
        serde_json::json!([]),
        serde_json::json!({}),
    );

    assert_eq!(bundle.manifest.metadata.id, "pure-test");
    assert!(bundle.enabled);
    assert_eq!(bundle.install_path, PathBuf::from("/path/to/plugin"));
}

#[test]
fn test_demo_tagged_plugins_start_disabled() {
    use super::super::discovery_core::default_enabled;
    let manifest = |tags: &[&str]| PluginManifest {
        schema: None,
        manifest_version: 1,
        metadata: PluginMetadata {
            id: "demo-test".to_string(),
            name: "Demo Test".to_string(),
            version: "1.0.0".to_string(),
            author: None,
            license: None,
            description: "Test description".to_string(),
            category: None,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            min_core_version: None,
        },
        runtime: PluginRuntime {
            runtime_type: "binary".to_string(),
            entrypoint: "bin/main".to_string(),
            min_python_version: None,
            dependencies_file: None,
            healthcheck_flag: None,
        },
        execution: None,
        assets: Vec::new(),
        consumes: Vec::new(),
    };
    assert!(default_enabled(&manifest(&[])));
    assert!(default_enabled(&manifest(&["vegetation", "rust"])));
    assert!(!default_enabled(&manifest(&["rust", "demo"])));
    assert!(!default_enabled(&manifest(&[" Demo "])));

    let inputs_spec = InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec!["image/jpeg".to_string()],
        requires_metadata: vec![],
        optional_metadata: vec![],
        supports_aoi: false,
        aoi_format: None,
    };
    let bundle = assemble_plugin_bundle(
        PathBuf::from("/path/to/demo"),
        manifest(&["demo"]),
        inputs_spec,
        serde_json::json!({}),
        serde_json::json!([]),
        serde_json::json!({}),
    );
    assert!(!bundle.enabled);
}

fn minimal_yaml_with_consumes(plugin_id: &str, consumes_block: &str) -> String {
    format!(
        r#"manifest_version: 1
metadata:
  id: {plugin_id}
  name: Test Plugin
  version: 1.0.0
  description: Test description
runtime:
  type: python
  entrypoint: main.py
parameters:
  - name: mask_source
    label: Mask Source
    type: select
    options:
      - auto
      - file
    default: auto
  - name: mask_path
    label: Mask Path
    type: string
    default: ""
  - name: threshold
    label: Threshold
    type: number
    default: 0.1
    min: 0.0
    max: 1.0
  - name: flag
    label: Flag
    type: boolean
    default: false
  - name: note
    label: Note
    type: string
    default: ""
inputs:
  granularity: single_image
  supported_mime_types:
    - image/jpeg
outputs:
  metrics: []
  artifacts: []
{consumes_block}"#
    )
}

#[test]
fn test_parse_plugin_yaml_accepts_valid_consumes_and_defaults_when_omitted() {
    use super::super::parse_and_validate_plugin_yaml;

    let without_consumes =
        parse_and_validate_plugin_yaml(&minimal_yaml_with_consumes("plug-a", ""))
            .expect("manifest without consumes should parse");
    assert!(without_consumes.manifest.consumes.is_empty());

    let with_consumes = parse_and_validate_plugin_yaml(&minimal_yaml_with_consumes(
        "vegetation-coverage-analytics",
        r#"consumes:
  - from_plugin: rgb-vegetation-detection
    artifact: vegetation_mask
    path_param: mask_path
    format_prefix: image/
    set_params:
      mask_source: file
"#,
    ))
    .expect("manifest with valid consumes should parse");

    assert_eq!(with_consumes.manifest.consumes.len(), 1);
    let rule = &with_consumes.manifest.consumes[0];
    assert_eq!(rule.from_plugin, "rgb-vegetation-detection");
    assert_eq!(rule.artifact, "vegetation_mask");
    assert_eq!(rule.path_param, "mask_path");
    assert_eq!(rule.format_prefix.as_deref(), Some("image/"));
    assert_eq!(
        rule.set_params.get("mask_source"),
        Some(&serde_json::json!("file"))
    );

    let bundle = assemble_plugin_bundle(
        PathBuf::from("/path/to/plugin"),
        with_consumes.manifest,
        with_consumes.inputs_spec,
        with_consumes.inputs_raw,
        with_consumes.parameters_raw,
        with_consumes.outputs_raw,
    );
    let summary = bundle.to_summary();
    assert_eq!(summary.consumes.len(), 1);
    assert_eq!(summary.consumes[0].from_plugin, "rgb-vegetation-detection");
    assert_eq!(summary.consumes[0].artifact, "vegetation_mask");
    assert_eq!(summary.consumes[0].path_param, "mask_path");
}

#[test]
fn test_parse_plugin_yaml_rejects_invalid_consumes() {
    use super::super::parse_and_validate_plugin_yaml;

    let cases = [
        (
            "self dependency",
            "rgb-vegetation-detection",
            r#"consumes:
  - from_plugin: rgb-vegetation-detection
    artifact: vegetation_mask
    path_param: mask_path
"#,
        ),
        (
            "invalid from_plugin id",
            "consumer-a",
            r#"consumes:
  - from_plugin: InvalidUpper
    artifact: vegetation_mask
    path_param: mask_path
"#,
        ),
        (
            "invalid artifact key",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: Bad-Key
    path_param: mask_path
"#,
        ),
        (
            "undeclared path_param",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: vegetation_mask
    path_param: missing_path
"#,
        ),
        (
            "non-string path_param",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: vegetation_mask
    path_param: threshold
"#,
        ),
        (
            "undeclared set_params key",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: vegetation_mask
    path_param: mask_path
    set_params:
      unknown_flag: true
"#,
        ),
        (
            "set_params targeting path_param",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: vegetation_mask
    path_param: mask_path
    set_params:
      mask_path: /tmp/fixed.png
"#,
        ),
        (
            "null value in set_params",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-plugin
    artifact: vegetation_mask
    path_param: mask_path
    set_params:
      mask_source: null
"#,
        ),
        (
            "duplicate path_param across entries",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
  - from_plugin: upstream-b
    artifact: mask_b
    path_param: mask_path
"#,
        ),
        (
            "empty format_prefix",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
    format_prefix: "   "
"#,
        ),
        (
            "invalid select option in set_params",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
    set_params:
      mask_source: invalid_opt
"#,
        ),
        (
            "out-of-range number in set_params",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
    set_params:
      threshold: 9.5
"#,
        ),
        (
            "invalid boolean in set_params",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
    set_params:
      flag: not_bool
"#,
        ),
        (
            "non-string value for string param in set_params",
            "consumer-a",
            r#"consumes:
  - from_plugin: upstream-a
    artifact: mask_a
    path_param: mask_path
    set_params:
      note: 123
"#,
        ),
    ];

    for (label, plugin_id, consumes_block) in cases {
        let yaml = minimal_yaml_with_consumes(plugin_id, consumes_block);
        let err = parse_and_validate_plugin_yaml(&yaml).unwrap_err();
        assert!(
            matches!(err, PluginError::SubcontractInvalid { .. }),
            "case '{label}' expected SubcontractInvalid, got {err:?}"
        );
    }
}
