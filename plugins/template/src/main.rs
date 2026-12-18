//! Starter plugin for the Aerial Analytics Platform. It returns sample metrics
//! so a new plugin can be built from a working implementation of the plugin contract.

use serde_json::{json, Value as JsonValue};
use serde_yaml::Value as YamlValue;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str =
    "Usage:\n  main --healthcheck\n  main --input <payload.yaml> --output <result.yaml>";

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn manifest_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    Some(executable.parent()?.parent()?.join("plugin.yaml"))
}

fn manifest_identity() -> (String, String) {
    let defaults = ("template-analysis-plugin".to_owned(), "1.2.0".to_owned());
    let Some(path) = manifest_path() else {
        return defaults;
    };
    let Ok(contents) = fs::read_to_string(path) else {
        return defaults;
    };
    let Ok(manifest) = serde_yaml::from_str::<YamlValue>(&contents) else {
        return defaults;
    };
    let metadata = manifest.get("metadata");
    let id = metadata
        .and_then(|value| value.get("id"))
        .and_then(YamlValue::as_str)
        .unwrap_or(&defaults.0)
        .to_owned();
    let version = metadata
        .and_then(|value| value.get("version"))
        .and_then(YamlValue::as_str)
        .unwrap_or(&defaults.1)
        .to_owned();
    (id, version)
}

fn healthcheck() -> ExitCode {
    let (plugin_id, version) = manifest_identity();
    println!(
        "{}",
        json!({
            "status": "healthy",
            "plugin_id": plugin_id,
            "version": version,
            "runtime": "binary"
        })
    );
    ExitCode::SUCCESS
}

fn write_result(path: &Path, result: &JsonValue) -> Result<(), String> {
    let yaml = serde_yaml::to_string(result).map_err(|error| error.to_string())?;
    fs::write(path, yaml).map_err(|error| format!("could not write result: {error}"))
}

fn run_analysis(input: &Path, output: &Path) -> ExitCode {
    let started = Instant::now();
    let payload = match fs::read_to_string(input)
        .map_err(|error| format!("could not read payload: {error}"))
        .and_then(|text| {
            serde_yaml::from_str::<YamlValue>(&text)
                .map_err(|error| format!("could not parse payload YAML: {error}"))
        }) {
        Ok(payload) => payload,
        Err(error) => {
            eprintln!("{error}");
            let result = failure_result("unknown", started.elapsed().as_millis() as u64, &error);
            if let Err(write_error) = write_result(output, &result) {
                eprintln!("{write_error}");
            }
            return ExitCode::FAILURE;
        }
    };

    let execution_id = payload
        .get("execution_id")
        .and_then(YamlValue::as_str)
        .unwrap_or("exec_unknown");
    let parameters = payload.get("parameters");
    let sample_value = parameters
        .and_then(|value| value.get("example_number"))
        .and_then(YamlValue::as_f64)
        .unwrap_or(0.5);
    let sample_enabled = parameters
        .and_then(|value| value.get("example_boolean"))
        .and_then(YamlValue::as_bool)
        .unwrap_or(true);
    let sample_count = if sample_enabled { 128 } else { 0 };
    let result = json!({
        "execution_id": execution_id,
        "status": "success",
        "execution_time_ms": started.elapsed().as_millis() as u64,
        "metrics": {
            "primary_metric": sample_value * 100.0,
            "count_metric": sample_count
        },
        "artifacts": {},
        "error": null
    });

    match write_result(output, &result) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn failure_result(execution_id: &str, elapsed_ms: u64, error: &str) -> JsonValue {
    json!({
        "execution_id": execution_id,
        "status": "failure",
        "execution_time_ms": elapsed_ms,
        "metrics": {},
        "artifacts": {},
        "error": error
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--healthcheck") {
        return healthcheck();
    }
    match (flag_value(&args, "--input"), flag_value(&args, "--output")) {
        (Some(input), Some(output)) => run_analysis(Path::new(input), Path::new(output)),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}
