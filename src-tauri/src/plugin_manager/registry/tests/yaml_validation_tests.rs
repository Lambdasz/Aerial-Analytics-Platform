use super::super::manifest_validator::parse_and_validate_plugin_yaml;
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::extract_parameters_slice;

fn plugin_yaml_with(
    id: &str,
    version: &str,
    runtime_type: &str,
    entrypoint: &str,
    category_line: &str,
) -> String {
    format!(
        r#"manifest_version: 1
metadata:
  id: "{id}"
  name: "Plugin {id}"
  version: "{version}"
  description: "Test plugin description"
{category_line}runtime:
  type: "{runtime_type}"
  entrypoint: "{entrypoint}"
parameters: []
inputs:
  granularity: "single_image"
  supported_mime_types:
    - "image/jpeg"
outputs:
  metrics: []
  artifacts: []
"#
    )
}

#[test]
fn test_parse_and_validate_plugin_yaml_header_rules() {
    let valid = plugin_yaml_with(
        "rgb-exg-test",
        "1.2.3",
        "python",
        "main.py",
        "  category: \"vegetation\"\n",
    );
    let validated = parse_and_validate_plugin_yaml(&valid).expect("plugin.yaml should be valid");
    assert_eq!(validated.manifest.metadata.id, "rgb-exg-test");
    assert_eq!(validated.manifest.metadata.version, "1.2.3");
    assert_eq!(validated.manifest.runtime.runtime_type, "python");

    let invalid_yaml = parse_and_validate_plugin_yaml("manifest_version: [broken").unwrap_err();
    assert!(matches!(invalid_yaml, PluginError::ManifestInvalid { .. }));

    let bad_semver = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "rgb-exg", "v1.2", "python", "main.py", "",
    ))
    .unwrap_err();
    assert!(matches!(bad_semver, PluginError::ManifestInvalid { .. }));

    let bad_id = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "RGB Invalid ID",
        "1.0.0",
        "python",
        "main.py",
        "",
    ))
    .unwrap_err();
    assert!(matches!(bad_id, PluginError::ManifestInvalid { .. }));

    let bad_rt = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "rgb-test",
        "1.0.0",
        "docker",
        "entrypoint.sh",
        "",
    ))
    .unwrap_err();
    assert!(matches!(bad_rt, PluginError::ManifestInvalid { .. }));

    let traversal = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "rgb-traversal",
        "1.0.0",
        "python",
        "../outside/main.py",
        "",
    ))
    .unwrap_err();
    assert!(matches!(traversal, PluginError::ManifestInvalid { .. }));

    let abs_entry = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "rgb-abs",
        "1.0.0",
        "python",
        "/etc/shadow",
        "",
    ))
    .unwrap_err();
    assert!(matches!(abs_entry, PluginError::ManifestInvalid { .. }));

    let bad_cat = parse_and_validate_plugin_yaml(&plugin_yaml_with(
        "rgb-cat-test",
        "1.0.0",
        "python",
        "main.py",
        "  category: \"crypto_mining\"\n",
    ))
    .unwrap_err();
    assert!(matches!(bad_cat, PluginError::ManifestInvalid { .. }));
}

#[test]
fn test_parse_and_validate_plugin_yaml_semver_edge_cases() {
    for valid in ["0.0.0", "1.2.3", "12.345.6789"] {
        let res = parse_and_validate_plugin_yaml(&plugin_yaml_with(
            "semver-ok",
            valid,
            "python",
            "main.py",
            "",
        ));
        assert!(res.is_ok(), "Expected '{}' to be valid semver", valid);
    }

    for invalid in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1..3",
        ".1.2",
        "1.2.",
        "v1.2.3",
        "1.2.3-alpha",
        "1.2.a",
    ] {
        let err = parse_and_validate_plugin_yaml(&plugin_yaml_with(
            "semver-bad",
            invalid,
            "python",
            "main.py",
            "",
        ))
        .unwrap_err();
        assert!(
            matches!(err, PluginError::ManifestInvalid { .. }),
            "Expected '{}' to fail ManifestInvalid, got {:?}",
            invalid,
            err
        );
    }
}

#[test]
fn test_parse_and_validate_plugin_yaml_valid_with_inline_sections_and_examples() {
    let yaml = r#"
$schema: "https://aerial-analytics.local/schemas/plugin.v1.yaml"
manifest_version: 1
metadata:
  id: "yaml-demo-plugin"
  name: "YAML Demo Plugin"
  version: "1.0.0"
  description: "Demo plugin in unified YAML format"
  category: "vegetation"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters:
  - name: "threshold"
    label: "Threshold"
    type: "number"
    default: 0.25
inputs:
  granularity: "single_image"
  supported_mime_types:
    - "image/jpeg"
    - "image/png"
  supports_aoi: true
outputs:
  metrics:
    - key: "veg_pct"
      label: "Vegetation Coverage"
      type: "float"
  artifacts: []
examples:
  payload:
    output_dir: "/absolute/nonexistent"
  result:
    status: "success"
    metrics:
      veg_pct: 42.5
"#;

    let validated =
        parse_and_validate_plugin_yaml(yaml).expect("valid plugin.yaml must parse and validate");
    assert_eq!(validated.manifest.metadata.id, "yaml-demo-plugin");
    assert_eq!(validated.manifest.metadata.version, "1.0.0");
    assert_eq!(validated.manifest.runtime.runtime_type, "python");
    assert_eq!(validated.inputs_spec.granularity, "single_image");
    assert!(extract_parameters_slice(&validated.parameters_raw).is_some());
    assert_eq!(
        extract_parameters_slice(&validated.parameters_raw)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn test_parse_and_validate_plugin_yaml_rejects_unknown_top_level_key() {
    let yaml = r#"
manifest_version: 1
metadata:
  id: "yaml-unknown-key"
  name: "Unknown Key"
  version: "1.0.0"
  description: "Should fail"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
inputs:
  granularity: "single_image"
  supported_mime_types: ["image/jpeg"]
outputs:
  metrics: []
unexpected_field: true
"#;

    let err = parse_and_validate_plugin_yaml(yaml).unwrap_err();
    match err {
        PluginError::ManifestInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected ManifestInvalid, got {:?}", other),
    }
}

#[test]
fn test_parse_and_validate_plugin_yaml_empty_and_non_string_keys() {
    for bad_yaml in ["# comment\n", "{1: bad}"] {
        let err = parse_and_validate_plugin_yaml(bad_yaml).unwrap_err();
        match err {
            PluginError::ManifestInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
            other => panic!(
                "Expected ManifestInvalid for {:?}, got {:?}",
                bad_yaml, other
            ),
        }
    }
}
