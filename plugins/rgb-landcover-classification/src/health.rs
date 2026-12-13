//! `--healthcheck` report. Pure: the caller supplies what it found on disk.
//!
//! The plugin is only healthy when it can actually classify an image with
//! its default configuration: the binary must be built with the `onnx`
//! feature and the default `.onnx` weights must exist. Anything else is
//! reported as `unhealthy` with the reason, so the Plugin Manager does not
//! show a green status for a plugin whose every run would fail.

use serde_json::{json, Value};

/// What the shell found when probing the runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthProbe {
    /// The binary was compiled with `--features onnx`.
    pub onnx_compiled: bool,
    /// The default weights path from `plugin.yaml`, as resolved.
    pub weights_path: String,
    /// That path is an existing file.
    pub weights_found: bool,
}

/// Builds the healthcheck report for `probe`.
pub fn health_report(plugin_id: &str, version: &str, probe: &HealthProbe) -> Value {
    let mut problems = Vec::new();
    if !probe.onnx_compiled {
        problems.push(
            "built without the 'onnx' feature; rebuild with `cargo build --release --features onnx`"
                .to_string(),
        );
    }
    if !probe.weights_found {
        problems.push(format!(
            "model weights not found at '{}'; download them from the Plugin Manager",
            probe.weights_path
        ));
    }
    json!({
        "status": if problems.is_empty() { "healthy" } else { "unhealthy" },
        "plugin_id": plugin_id,
        "version": version,
        "details": {
            "runtime": "rust-functional-core",
            "model_family": "DeepLabV3+",
            "supported_backbones": ["resnet101", "xception"],
            "onnx_runtime_enabled": probe.onnx_compiled,
            "weights_path": probe.weights_path,
            "weights_found": probe.weights_found,
        },
        "error": if problems.is_empty() { Value::Null } else { Value::String(problems.join("; ")) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(onnx: bool, found: bool) -> HealthProbe {
        HealthProbe {
            onnx_compiled: onnx,
            weights_path: "models/x.onnx".into(),
            weights_found: found,
        }
    }

    #[test]
    fn healthy_only_with_onnx_and_weights() {
        let report = health_report("p", "1.0.0", &probe(true, true));
        assert_eq!(report["status"], "healthy");
        assert!(report["error"].is_null());
    }

    #[test]
    fn missing_weights_or_runtime_is_unhealthy_with_reasons() {
        let report = health_report("p", "1.0.0", &probe(false, false));
        assert_eq!(report["status"], "unhealthy");
        let error = report["error"].as_str().unwrap();
        assert!(error.contains("'onnx' feature"), "{error}");
        assert!(error.contains("models/x.onnx"), "{error}");
        assert_eq!(
            health_report("p", "1.0.0", &probe(true, false))["status"],
            "unhealthy"
        );
        assert_eq!(
            health_report("p", "1.0.0", &probe(false, true))["status"],
            "unhealthy"
        );
    }
}
