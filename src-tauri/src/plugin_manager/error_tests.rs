use super::*;

#[test]
fn test_plugin_error_codes() {
    assert_eq!(
        PluginError::NotFound("test".into()).code(),
        "PLUGIN_NOT_FOUND"
    );
    assert_eq!(
        PluginError::ManifestInvalid {
            path: "p".into(),
            message: "m".into()
        }
        .code(),
        "MANIFEST_INVALID"
    );
    assert_eq!(
        PluginError::SubcontractInvalid {
            path: "p".into(),
            message: "m".into()
        }
        .code(),
        "SUBCONTRACT_INVALID"
    );
    assert_eq!(
        PluginError::SecurityViolation("sec".into()).code(),
        "SECURITY_VIOLATION"
    );
    assert_eq!(
        PluginError::ArchiveError("zip".into()).code(),
        "ARCHIVE_ERROR"
    );
    assert_eq!(
        PluginError::StateError("state".into()).code(),
        "STATE_ERROR"
    );
    assert_eq!(
        PluginError::HealthcheckFailed("p".into(), "fail".into()).code(),
        "HEALTHCHECK_FAILED"
    );
    assert_eq!(
        PluginError::ExecutionError("exec".into()).code(),
        "EXECUTION_ERROR"
    );
    assert_eq!(PluginError::Io("io".into()).code(), "IO_ERROR");
    assert_eq!(PluginError::Timeout(10).code(), "EXECUTION_TIMEOUT");
    assert_eq!(
        PluginError::JobNotFound("job-123".into()).code(),
        "JOB_NOT_FOUND"
    );
    assert_eq!(
        PluginError::PluginUnavailable("plug-1".into()).code(),
        "PLUGIN_UNAVAILABLE"
    );
    assert_eq!(
        PluginError::NotCompleted("job-123".into()).code(),
        "JOB_NOT_COMPLETED"
    );
    assert_eq!(
        PluginError::ArtifactMissing("artifact.png".into()).code(),
        "ARTIFACT_MISSING"
    );
    assert_eq!(
        PluginError::SpawnFailed("spawn".into()).code(),
        "SPAWN_FAILED"
    );
    assert_eq!(
        PluginError::Serialization("bad json".into()).code(),
        "SERIALIZATION_ERROR"
    );
}

#[test]
fn test_explicit_serialization_error_and_context_preservation() {
    let bad_json = "{ invalid_json: ";
    let serde_err = serde_json::from_str::<serde_json::Value>(bad_json).unwrap_err();
    // Explicit conversion required; blanket From<serde_json::Error> is intentionally omitted
    // to prevent silent context loss across manifest and subcontract loading paths.
    let plugin_err = PluginError::Serialization(serde_err.to_string());
    assert_eq!(plugin_err.code(), "SERIALIZATION_ERROR");

    let manifest_err = PluginError::ManifestInvalid {
        path: "plugin.yaml".to_string(),
        message: serde_err.to_string(),
    };
    assert_eq!(manifest_err.code(), "MANIFEST_INVALID");
    assert!(manifest_err.to_string().contains("plugin.yaml"));

    let cmd_err: CommandError = plugin_err.into();
    assert_eq!(cmd_err.code, "SERIALIZATION_ERROR");
}

#[test]
fn test_command_error_from_plugin_error() {
    let err = PluginError::Timeout(15);
    let cmd_err: CommandError = err.into();

    assert_eq!(cmd_err.code, "EXECUTION_TIMEOUT");
    assert_eq!(cmd_err.message, "Execution timed out after 15 seconds");
    assert_eq!(
        cmd_err.to_string(),
        "[EXECUTION_TIMEOUT]: Execution timed out after 15 seconds"
    );
}

#[test]
fn test_command_error_serde_roundtrip() {
    let original = CommandError {
        code: "EXECUTION_TIMEOUT".to_string(),
        message: "Process timed out".to_string(),
    };

    let json = serde_json::to_string(&original).expect("serialize CommandError");
    let deserialized: CommandError = serde_json::from_str(&json).expect("deserialize CommandError");

    assert_eq!(original, deserialized);
}
