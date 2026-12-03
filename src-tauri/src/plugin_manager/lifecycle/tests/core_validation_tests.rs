use std::path::PathBuf;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::lifecycle::install_validator::{
    assemble_user_plugin_bundle, resolve_staged_plugin_root, validate_custom_parameters,
    validate_installation_preconditions,
};
use crate::plugin_manager::models::PluginSource;

use super::fixtures::{make_inputs_spec, make_manifest};

#[test]
fn test_resolve_staged_plugin_root_pure() {
    let root = PathBuf::from("/staging");

    // 1. Root manifest exists
    let res = resolve_staged_plugin_root(&root, true, vec![]);
    assert_eq!(res.unwrap(), root);

    // 2. Single subdirectory candidate
    let sub = PathBuf::from("/staging/my-plugin");
    let res = resolve_staged_plugin_root(&root, false, vec![sub.clone()]);
    assert_eq!(res.unwrap(), sub);

    // 3. No candidates
    let res = resolve_staged_plugin_root(&root, false, vec![]);
    assert!(matches!(res, Err(PluginError::ManifestInvalid { .. })));

    // 4. Ambiguous candidates (>1)
    let sub2 = PathBuf::from("/staging/other-plugin");
    let res = resolve_staged_plugin_root(&root, false, vec![sub, sub2]);
    assert!(matches!(res, Err(PluginError::ManifestInvalid { .. })));
}

#[test]
fn test_resolve_staged_plugin_root_requires_plugin_yaml() {
    let root = PathBuf::from("/staging");

    match resolve_staged_plugin_root(&root, false, vec![]).unwrap_err() {
        PluginError::ManifestInvalid { path, message } => {
            assert_eq!(path, "plugin.yaml");
            assert!(
                message.contains("plugin.yaml"),
                "Expected plugin.yaml in message, got: {message}"
            );
        }
        other => panic!("Expected ManifestInvalid, got {:?}", other),
    }

    let candidates = vec![
        PathBuf::from("/staging/plugin-a"),
        PathBuf::from("/staging/plugin-b"),
    ];
    match resolve_staged_plugin_root(&root, false, candidates).unwrap_err() {
        PluginError::ManifestInvalid { path, message } => {
            assert_eq!(path, "plugin.yaml");
            assert!(
                message.contains("plugin.yaml"),
                "Expected ambiguous plugin.yaml message, got: {message}"
            );
        }
        other => panic!("Expected ManifestInvalid, got {:?}", other),
    }
}

#[test]
fn test_validate_installation_preconditions_pure() {
    // 1. Invalid ID
    let res = validate_installation_preconditions("INVALID_ID", false, None, None);
    assert!(matches!(res, Err(PluginError::SecurityViolation(_))));

    // 2. Active job running
    let res = validate_installation_preconditions("valid-id", true, None, None);
    assert!(matches!(res, Err(PluginError::ExecutionError(_))));

    // 3. Cannot overwrite builtin in registry
    let res = validate_installation_preconditions("valid-id", false, Some("builtin"), None);
    assert!(matches!(res, Err(PluginError::SecurityViolation(_))));

    // 4. Cannot overwrite builtin in state store
    let res =
        validate_installation_preconditions("valid-id", false, None, Some(&PluginSource::Builtin));
    assert!(matches!(res, Err(PluginError::SecurityViolation(_))));

    // 5. Valid installation (new user plugin or user plugin overwrite)
    let res = validate_installation_preconditions(
        "valid-id",
        false,
        Some("user"),
        Some(&PluginSource::User),
    );
    assert!(res.is_ok());
}

#[test]
fn test_assemble_user_plugin_bundle_pure() {
    let manifest = make_manifest("user-test", "1.0.0");
    let inputs_spec = make_inputs_spec();

    let bundle = assemble_user_plugin_bundle(
        PathBuf::from("/plugins/user-test"),
        manifest,
        inputs_spec,
        serde_json::json!({}),
        serde_json::json!({"parameters": []}),
        serde_json::json!({}),
    );

    assert_eq!(bundle.manifest.metadata.id, "user-test");
    assert_eq!(bundle.source, "user");
    assert!(bundle.enabled);
    assert_eq!(bundle.install_path, PathBuf::from("/plugins/user-test"));
}

#[test]
fn test_validate_custom_parameters_valid_and_invalid() {
    let schema = serde_json::json!({
        "parameters": [
            { "name": "enabled_flag", "type": "boolean" },
            { "name": "label", "type": "string" },
            { "name": "mode", "type": "select", "options": ["FAST", "ACCURATE"] },
            { "name": "threshold", "type": "number", "min": 0.0, "max": 1.0 },
            { "name": "broken_type", "type": "matrix" }
        ]
    });

    // Valid multi-entry object across parameter types
    let valid = serde_json::json!({
        "enabled_flag": true,
        "label": "field-a",
        "mode": "ACCURATE",
        "threshold": 0.75
    });
    assert!(validate_custom_parameters(&schema, &valid).is_ok());
    assert!(validate_custom_parameters(&schema, &serde_json::json!({})).is_ok());

    // Non-object root
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!(["not-an-object"])),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Unknown parameter
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "unknown": 1 })),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Invalid boolean
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "enabled_flag": "yes" })),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Invalid string
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "label": 42 })),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Invalid select non-string & out-of-options
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "mode": 123 })),
        Err(PluginError::SubcontractInvalid { .. })
    ));
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "mode": "TURBO" })),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Invalid number type & bounds
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "threshold": "high" })),
        Err(PluginError::SubcontractInvalid { .. })
    ));
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "threshold": -0.01 })),
        Err(PluginError::SubcontractInvalid { .. })
    ));
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "threshold": 1.01 })),
        Err(PluginError::SubcontractInvalid { .. })
    ));

    // Unsupported schema parameter type
    assert!(matches!(
        validate_custom_parameters(&schema, &serde_json::json!({ "broken_type": "x" })),
        Err(PluginError::SubcontractInvalid { .. })
    ));
}

#[test]
fn test_validate_custom_parameters_accepts_top_level_array_and_empty_array() {
    let array_schema = serde_json::json!([
        {
            "name": "thresh",
            "label": "T",
            "type": "number",
            "default": 0.5,
            "min": 0.0,
            "max": 1.0
        }
    ]);

    assert!(
        validate_custom_parameters(&array_schema, &serde_json::json!({ "thresh": 0.75 })).is_ok()
    );
    assert!(validate_custom_parameters(&array_schema, &serde_json::json!({})).is_ok());

    match validate_custom_parameters(&array_schema, &serde_json::json!({ "thresh": 1.5 }))
        .unwrap_err()
    {
        PluginError::SubcontractInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected SubcontractInvalid, got {:?}", other),
    }

    match validate_custom_parameters(&array_schema, &serde_json::json!({ "unknown": 1 }))
        .unwrap_err()
    {
        PluginError::SubcontractInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected SubcontractInvalid, got {:?}", other),
    }

    let empty_schema = serde_json::json!([]);
    assert!(validate_custom_parameters(&empty_schema, &serde_json::json!({})).is_ok());
    match validate_custom_parameters(&empty_schema, &serde_json::json!({ "unknown": true }))
        .unwrap_err()
    {
        PluginError::SubcontractInvalid { path, .. } => assert_eq!(path, "plugin.yaml"),
        other => panic!("Expected SubcontractInvalid, got {:?}", other),
    }
}
