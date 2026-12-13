//! Pure discovery assembly, healthcheck payload parsing, and state transitions.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, or app state access.

use std::path::{Path, PathBuf};

use rayon::prelude::*;

use super::super::models::{
    CachedHealthcheck, HealthStatusDto, InputsSpec, PluginBundle, PluginManifest, PluginSource,
    PluginStateRecord, PluginStateStore,
};
use super::manifest_validator::parse_and_validate_plugin_yaml;

/// Tag that marks a plugin as a demo or starter: it returns sample values,
/// not real analysis, so it is discovered disabled.
pub(crate) const DEMO_TAG: &str = "demo";

/// Whether a newly discovered plugin starts enabled: every plugin except one
/// tagged [`DEMO_TAG`] in `metadata.tags`. A saved `plugin_state.yaml` entry
/// still overrides this, so a user can enable a demo plugin deliberately.
///
/// # Purity
/// Pure predicate over the manifest.
pub(crate) fn default_enabled(manifest: &PluginManifest) -> bool {
    !manifest
        .metadata
        .tags
        .iter()
        .any(|tag| tag.trim().eq_ignore_ascii_case(DEMO_TAG))
}

/// Assembles a `PluginBundle` from validated components.
///
/// # Purity
/// Pure deterministic constructor; zero I/O, zero side effects.
pub(super) fn assemble_plugin_bundle(
    install_path: PathBuf,
    manifest: PluginManifest,
    inputs_spec: InputsSpec,
    inputs_raw: serde_json::Value,
    parameters_raw: serde_json::Value,
    outputs_raw: serde_json::Value,
) -> PluginBundle {
    let enabled = default_enabled(&manifest);
    PluginBundle {
        install_path,
        manifest,
        inputs_spec,
        inputs_raw,
        parameters_raw,
        outputs_raw,
        enabled,
        source: "builtin".to_string(),
        health_status: "unknown".to_string(),
        custom_parameters: serde_json::json!({}),
    }
}

/// Parses structured YAML/JSON healthcheck output from stdout or stderr, accepting only object/mapping payloads.
///
/// # Purity
/// Pure deterministic parser; zero I/O, zero side effects.
pub(super) fn parse_healthcheck_value(raw: &str) -> Option<serde_json::Value> {
    serde_yaml::from_str::<serde_json::Value>(raw)
        .ok()
        .filter(|val| val.is_object())
}

/// Raw pre-read `plugin.yaml` contract for a single plugin directory entry discovered on disk.
///
/// Used as the pure input boundary between [`super::discovery_io`] (filesystem I/O)
/// and [`build_discovery_output`] (parallel validation & bundle assembly).
#[derive(Debug, Clone)]
pub(super) struct DiscoveredPluginCandidate {
    pub plugin_dir: PathBuf,
    pub plugin_yaml_raw: String,
}

/// Deterministic output of pure parallel plugin discovery validation.
#[derive(Debug, Default, Clone)]
pub(super) struct DiscoveryOutput {
    pub bundles: Vec<PluginBundle>,
    pub warnings: Vec<String>,
}

fn validate_discovered_candidate(
    candidate: DiscoveredPluginCandidate,
) -> Result<PluginBundle, String> {
    let validated = parse_and_validate_plugin_yaml(&candidate.plugin_yaml_raw).map_err(|e| {
        format!(
            "Warning: skipping invalid plugin contract at {:?}: {}",
            candidate.plugin_dir.join("plugin.yaml"),
            e
        )
    })?;

    Ok(assemble_plugin_bundle(
        candidate.plugin_dir,
        validated.manifest,
        validated.inputs_spec,
        validated.inputs_raw,
        validated.parameters_raw,
        validated.outputs_raw,
    ))
}

/// Formats a warning for a plugin directory containing a legacy `manifest.json` without `plugin.yaml`.
///
/// # Purity
/// Pure deterministic string formatting; zero I/O, zero logging side effects.
pub(super) fn legacy_manifest_skip_warning(plugin_dir: &Path) -> String {
    format!(
        "Warning: skipping legacy plugin at {:?}: found manifest.json without plugin.yaml",
        plugin_dir
    )
}

/// Validates pre-read plugin candidates in parallel and assembles a deterministic [`DiscoveryOutput`].
///
/// Invalid candidates are converted into warning strings rather than failing the batch or
/// printing to stderr. Both `bundles` (sorted by `manifest.metadata.id`) and `warnings`
/// (lexicographically sorted) are deterministic regardless of input ordering.
///
/// # Purity
/// Pure parallel computation via `rayon`; zero I/O, zero logging side effects, zero mutation of external state.
///
/// # Complexity
/// Time: `O(n * s + n log n)` total work across `n` candidates of average YAML size `s` (parallelized
/// validation and `par_sort_unstable_by` over valid bundles); Space: `O(n * s)`.
pub(super) fn build_discovery_output(
    candidates: Vec<DiscoveredPluginCandidate>,
) -> DiscoveryOutput {
    let results: Vec<Result<PluginBundle, String>> = candidates
        .into_par_iter()
        .map(validate_discovered_candidate)
        .collect();

    let (mut bundles, mut warnings) = results.into_iter().fold(
        (Vec::new(), Vec::new()),
        |(mut bundles, mut warnings), res| {
            match res {
                Ok(bundle) => bundles.push(bundle),
                Err(warning) => warnings.push(warning),
            }
            (bundles, warnings)
        },
    );

    bundles.par_sort_unstable_by(|a, b| a.manifest.metadata.id.cmp(&b.manifest.metadata.id));
    warnings.sort();

    DiscoveryOutput { bundles, warnings }
}

/// Input fields describing a completed plugin health check for [`with_healthcheck_state`].
#[derive(Debug, Clone)]
pub(super) struct HealthcheckStateInput<'a> {
    pub plugin_id: &'a str,
    pub bundle_version: &'a str,
    pub source: PluginSource,
    pub enabled: bool,
    pub status: &'a str,
    pub error_msg: Option<&'a str>,
    pub now_iso: &'a str,
}

/// Returns a new [`PluginStateStore`] with the plugin's latest health check recorded.
///
/// Creates a [`PluginStateRecord`] if `plugin_id` is absent, or updates `last_healthcheck`
/// on the existing record while preserving its `installed_at`, `custom_parameters`, and `stats`.
///
/// # Purity
/// Pure immutable state transition; clones `&PluginStateStore` without mutating the caller's
/// value, performs no I/O, and reads no system clock (`now_iso` is passed explicitly).
pub(super) fn with_healthcheck_state(
    store: &PluginStateStore,
    input: &HealthcheckStateInput<'_>,
) -> PluginStateStore {
    store.with_updated_record(
        input.plugin_id,
        input.now_iso,
        || {
            PluginStateRecord::new_default(
                input.bundle_version,
                input.source.clone(),
                input.enabled,
                input.now_iso,
            )
        },
        |record| {
            record.last_healthcheck = Some(CachedHealthcheck {
                status: input.status.to_string(),
                checked_at: input.now_iso.to_string(),
                message: input.error_msg.map(ToString::to_string),
            });
        },
    )
}

/// Builds an `"unhealthy"` [`HealthStatusDto`] with the given error message and optional details.
///
/// # Purity
/// Pure constructor; zero I/O, zero mutation.
pub(super) fn unhealthy_dto(
    plugin_id: String,
    version: String,
    details: Option<serde_json::Value>,
    error: impl Into<String>,
) -> HealthStatusDto {
    HealthStatusDto {
        status: "unhealthy".to_string(),
        plugin_id,
        version,
        details,
        error: Some(error.into()),
    }
}

/// Interprets a completed healthcheck subprocess exit status and stdout/stderr into a [`HealthStatusDto`].
///
/// # Purity
/// Pure deterministic interpreter; zero I/O, zero mutation.
pub(super) fn resolve_healthcheck_outcome(
    plugin_id: String,
    version: String,
    success: bool,
    exit_label: &str,
    stdout_str: &str,
    stderr_str: &str,
) -> HealthStatusDto {
    if success {
        return match parse_healthcheck_value(stdout_str) {
            Some(val) => HealthStatusDto {
                status: val
                    .get("status")
                    .and_then(|s| s.as_str())
                    .unwrap_or("healthy")
                    .to_string(),
                plugin_id,
                version,
                error: val
                    .get("error")
                    .and_then(|e| e.as_str())
                    .map(ToString::to_string),
                details: Some(val),
            },
            None => HealthStatusDto {
                status: "healthy".to_string(),
                plugin_id,
                version,
                details: None,
                error: None,
            },
        };
    }

    let structured = [
        (stderr_str, parse_healthcheck_value(stderr_str)),
        (stdout_str, parse_healthcheck_value(stdout_str)),
    ]
    .into_iter()
    .find_map(|(raw, parsed)| {
        let val = parsed?;
        let msg = val
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or(raw)
            .to_string();
        Some((msg, Some(val)))
    });

    let (error_msg, details) = structured.unwrap_or_else(|| {
        let fallback = [stderr_str.trim(), stdout_str.trim()]
            .into_iter()
            .find(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("Healthcheck process exited with status: {exit_label}"));
        (fallback, None)
    });

    unhealthy_dto(plugin_id, version, details, error_msg)
}
