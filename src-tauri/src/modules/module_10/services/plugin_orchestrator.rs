#![allow(dead_code)]

//! Automatic Module 2 plugin detection, orchestration, and result caching for Module 10.
//!
//! Ensures Module 10 automatically discovers and invokes registered plugins
//! (`rgb-vegetation-detection`, `vegetation-coverage-analytics`,
//! `rgb-landcover-classification`, `tree-detection-counting`) through Module 2's
//! [`crate::plugin_manager::executor`] without requiring repeated manual setup,
//! while reusing valid cached results in [`crate::plugin_manager::result_store`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::modules::module_01::SessionStore;
use crate::modules::module_10::analysis::{
    latest_before_after, observations_from_images, ImageObservation,
};
use crate::modules::module_10::errors::lock_err;
use crate::modules::module_10::repositories::{
    load_session_with_images, load_verified_session_pair,
};
use crate::modules::module_10::services::tree_count_service::{
    parse_and_validate_tree_run, TREE_DETECTION_PLUGIN_ID,
};
use crate::plugin_manager::assets::{self, AssetStatusDto};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::executor::{self, JobStatusDto, StartJobRequestDto};
use crate::plugin_manager::result_store::{self, ImagePluginResult};
use crate::AppState;

/// Module 4 plugin ID (RGB Vegetation Detection).
pub const RGB_VEG_DETECTION_PLUGIN_ID: &str = "rgb-vegetation-detection";
/// Module 5 plugin ID (Vegetation Coverage Analytics).
pub const VEG_COVERAGE_PLUGIN_ID: &str = "vegetation-coverage-analytics";
/// Module 8 plugin ID (RGB Land-Cover Classification).
pub const LAND_COVER_PLUGIN_ID: &str = "rgb-landcover-classification";

/// Ordered list of plugins Module 10 integrates with, paired with their role label.
const MODULE10_PLUGIN_SPECS: [(&str, &str); 4] = [
    (RGB_VEG_DETECTION_PLUGIN_ID, "module_4_vegetation_mask"),
    (VEG_COVERAGE_PLUGIN_ID, "module_5_vegetation_coverage"),
    (LAND_COVER_PLUGIN_ID, "module_8_land_cover"),
    (TREE_DETECTION_PLUGIN_ID, "module_7_tree_detection"),
];

/// Status of one upstream plugin as seen by Module 10.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporalPluginItemStatus {
    /// Plugin id.
    pub plugin_id: String,
    /// Plugin name.
    pub name: String,
    /// What the plugin contributes to the comparison.
    pub role: String,
    /// Whether the plugin is installed.
    pub installed: bool,
    /// Whether the plugin is enabled.
    pub enabled: bool,
    /// Whether the plugin's program file exists.
    pub binary_present: bool,
    /// Result of the last health check.
    pub health_status: String,
    /// Model files the plugin still needs to download.
    pub missing_assets: Vec<String>,
    /// Whether the plugin can run now.
    pub ready: bool,
    /// Whether a result for the baseline image is already stored.
    pub cached_before: bool,
    /// Whether a result for the comparison image is already stored.
    pub cached_after: bool,
    /// Why the plugin is not ready, if it is not.
    pub reason: Option<String>,
}

/// Summary of Module 10's automatic integration with Module 2 plugins.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporalPluginStatusReport {
    /// Status of each upstream plugin.
    pub plugins: Vec<TemporalPluginItemStatus>,
    /// Baseline image the status refers to, if any.
    pub before_image_id: Option<String>,
    /// Comparison image the status refers to, if any.
    pub after_image_id: Option<String>,
}

/// Summary of one auto-orchestration pass over a session pair.
#[derive(Debug, Clone, Default)]
pub struct OrchestrationSummary {
    /// Plugins that were run.
    pub executed: Vec<String>,
    /// Plugins whose stored results were reused.
    pub reused: Vec<String>,
    /// Plugins that were skipped, with the reason.
    pub skipped: Vec<(String, String)>,
}

/// Maps an image file path extension to a MIME type accepted by Module 2 plugins. Pure.
pub fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("tif" | "tiff") => "image/tiff",
        _ => "image/jpeg",
    }
}

/// Resolves whether a plugin bundle's declared executable/script exists on disk.
fn entrypoint_exists(install_path: &Path, entrypoint: &str, runtime_type: &str) -> bool {
    if runtime_type == "binary" {
        let base = install_path.join(entrypoint);
        if base.is_file() {
            return true;
        }
        if cfg!(windows) && !entrypoint.ends_with(".exe") {
            return install_path.join(format!("{entrypoint}.exe")).is_file();
        }
        false
    } else {
        install_path.join(entrypoint).is_file()
    }
}

/// Extracts the on-disk vegetation mask path from a stored plugin run if the file still exists. Pure over fs probe.
fn existing_mask_path(run: &ImagePluginResult) -> Option<String> {
    let artifacts = run.artifacts.as_object()?;
    for key in ["vegetation_mask", "mask_image", "mask_raster"] {
        if let Some(path_str) = artifacts
            .get(key)
            .and_then(|item| item.get("file_path"))
            .and_then(Value::as_str)
        {
            if Path::new(path_str).is_file() {
                return Some(path_str.to_string());
            }
        }
    }
    None
}

/// Checks whether a cached plugin result for `(image_id, plugin_id)` is valid and reusable.
fn has_valid_cached_result(runs: &[ImagePluginResult], image_id: &str, plugin_id: &str) -> bool {
    let Some(run) = runs.iter().find(|r| r.plugin_id == plugin_id) else {
        return false;
    };
    match plugin_id {
        RGB_VEG_DETECTION_PLUGIN_ID => {
            existing_mask_path(run).is_some()
                || run
                    .metrics
                    .get("green_coverage")
                    .and_then(Value::as_f64)
                    .is_some()
        }
        VEG_COVERAGE_PLUGIN_ID => run
            .metrics
            .get("coverage_percentage")
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite),
        LAND_COVER_PLUGIN_ID => {
            let obj = match run.metrics.as_object() {
                Some(o) => o,
                None => return false,
            };
            [
                "dominant_class",
                "land_cover_class",
                "vegetation_pct",
                "bare_soil_pct",
                "water_pct",
                "built_up_pct",
                "other_pct",
            ]
            .iter()
            .any(|k| obj.contains_key(*k))
        }
        TREE_DETECTION_PLUGIN_ID => parse_and_validate_tree_run("cache", image_id, run).is_ok(),
        _ => true,
    }
}

/// Evaluates readiness of one plugin in the registry (no network, no subprocess).
fn evaluate_plugin_readiness(
    plugin_id: &str,
    role: &str,
    bundle: Option<&crate::plugin_manager::models::PluginBundle>,
    before_runs: &[ImagePluginResult],
    after_runs: &[ImagePluginResult],
    before_image_id: Option<&str>,
    after_image_id: Option<&str>,
) -> TemporalPluginItemStatus {
    let cached_before =
        before_image_id.is_some_and(|id| has_valid_cached_result(before_runs, id, plugin_id));
    let cached_after =
        after_image_id.is_some_and(|id| has_valid_cached_result(after_runs, id, plugin_id));

    let Some(bundle) = bundle else {
        return TemporalPluginItemStatus {
            plugin_id: plugin_id.to_string(),
            name: plugin_id.to_string(),
            role: role.to_string(),
            installed: false,
            enabled: false,
            binary_present: false,
            health_status: "not_installed".to_string(),
            missing_assets: Vec::new(),
            ready: false,
            cached_before,
            cached_after,
            reason: Some("Plugin is not installed in the Plugin Manager.".to_string()),
        };
    };

    let name = bundle.manifest.metadata.name.clone();
    let enabled = bundle.enabled;
    let binary_present = entrypoint_exists(
        &bundle.install_path,
        &bundle.manifest.runtime.entrypoint,
        &bundle.manifest.runtime.runtime_type,
    );
    let asset_list: Vec<AssetStatusDto> =
        assets::asset_statuses(plugin_id, &bundle.manifest.assets);
    let missing_assets: Vec<String> = asset_list
        .into_iter()
        .filter(|a| !a.present)
        .map(|a| a.path)
        .collect();

    let (ready, reason) = if !enabled {
        (
            false,
            Some("Plugin is disabled in Module 2 Plugin Manager.".to_string()),
        )
    } else if !binary_present {
        (
            false,
            Some("Plugin binary is missing. Reinstall the plugin zip built for this system from the Plugin Manager.".to_string()),
        )
    } else if !missing_assets.is_empty() {
        (
            false,
            Some(format!(
                "Required model asset(s) not downloaded: {}",
                missing_assets.join(", ")
            )),
        )
    } else {
        (true, None)
    };

    let effective_health = if !binary_present {
        "unhealthy".to_string()
    } else if bundle.health_status == "unhealthy" && binary_present && missing_assets.is_empty() {
        "ready".to_string()
    } else {
        bundle.health_status.clone()
    };

    TemporalPluginItemStatus {
        plugin_id: plugin_id.to_string(),
        name,
        role: role.to_string(),
        installed: true,
        enabled,
        binary_present,
        health_status: effective_health,
        missing_assets,
        ready,
        cached_before,
        cached_after,
        reason,
    }
}

/// Inspects Module 2 plugin readiness and SQLite cache status for Module 10.
pub async fn get_temporal_plugin_status_impl(
    state: &AppState,
    store: &SessionStore,
    before_session_id: Option<Uuid>,
    after_session_id: Option<Uuid>,
) -> Result<TemporalPluginStatusReport, CommandError> {
    let (before_id, after_id, before_runs, after_runs) = {
        let state_clone = state.clone();
        let store_clone = store.clone();
        tokio::task::spawn_blocking(move || -> Result<_, CommandError> {
            let pick_latest = |sid: Option<Uuid>| -> Option<Uuid> {
                let sid = sid?;
                let (_, images) = load_session_with_images(&store_clone, sid).ok()?;
                observations_from_images(&images)
                    .observations
                    .into_iter()
                    .max_by(|a, b| a.captured_at.cmp(&b.captured_at))
                    .map(|obs| obs.image_id)
            };
            let b_id = pick_latest(before_session_id);
            let a_id = pick_latest(after_session_id);
            let conn = state_clone.db.lock().map_err(lock_err)?;
            let b_runs = b_id
                .and_then(|id| result_store::latest_for_image(&conn, &id.to_string()).ok())
                .unwrap_or_default();
            let a_runs = a_id
                .and_then(|id| result_store::latest_for_image(&conn, &id.to_string()).ok())
                .unwrap_or_default();
            Ok((
                b_id.map(|id| id.to_string()),
                a_id.map(|id| id.to_string()),
                b_runs,
                a_runs,
            ))
        })
        .await
        .map_err(|e| CommandError {
            code: "TEMPORAL_TASK_JOIN_ERROR".to_string(),
            message: format!("plugin status task failed: {e}"),
        })??
    };

    let registry = state.plugins.read().await;
    let plugins = MODULE10_PLUGIN_SPECS
        .iter()
        .map(|(plugin_id, role)| {
            evaluate_plugin_readiness(
                plugin_id,
                role,
                registry.plugins.get(*plugin_id),
                &before_runs,
                &after_runs,
                before_id.as_deref(),
                after_id.as_deref(),
            )
        })
        .collect();

    Ok(TemporalPluginStatusReport {
        plugins,
        before_image_id: before_id,
        after_image_id: after_id,
    })
}

/// Executes a single plugin job through Module 2's executor, awaits completion,
/// and persists its metrics & artifacts into `result_store`.
async fn run_plugin_and_persist(
    state: &AppState,
    app: Option<tauri::AppHandle>,
    plugin_id: &str,
    session_id: Uuid,
    observation: &ImageObservation,
    parameters: HashMap<String, Value>,
) -> Result<ImagePluginResult, String> {
    let image_path = PathBuf::from(&observation.file_path);
    if !image_path.is_file() {
        return Err(format!(
            "source image '{}' does not exist on disk",
            observation.file_path
        ));
    }

    let request = StartJobRequestDto {
        plugin_id: plugin_id.to_string(),
        session_id: Some(session_id.to_string()),
        target_image_path: observation.file_path.clone(),
        mime_type: mime_type_for_path(&image_path).to_string(),
        aoi: None,
        parameters,
        metadata: None,
    };

    let session_store = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let db_path = conn
            .path()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| "database path unavailable for SessionStore".to_string())?;
        SessionStore::new(db_path)
    };

    let handle = executor::start_plugin_job_internal(request, app, state, &session_store)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    // Poll job status with short backoff until completed/failed/aborted.
    loop {
        let status = executor::get_job_status_internal(&handle.job_id, state)
            .await
            .map_err(|e| e.to_string())?;
        match status {
            JobStatusDto::Queued | JobStatusDto::Running { .. } => {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
            JobStatusDto::Completed { .. } => break,
            JobStatusDto::Failed { error } => return Err(error),
            JobStatusDto::Aborted => return Err("plugin job was aborted".to_string()),
        }
    }

    let job_result = executor::get_job_result_internal(&handle.job_id, state)
        .await
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

    if job_result.status.eq_ignore_ascii_case("error")
        || job_result.status.eq_ignore_ascii_case("failed")
    {
        return Err(job_result
            .error
            .unwrap_or_else(|| format!("plugin '{plugin_id}' returned error status")));
    }

    let metrics_val = serde_json::to_value(&job_result.metrics).unwrap_or_else(|_| json!({}));
    let artifacts_val = serde_json::to_value(&job_result.artifacts).unwrap_or_else(|_| json!({}));
    let image_id_str = observation.image_id.to_string();
    let session_id_str = session_id.to_string();
    let plugin_id_owned = plugin_id.to_string();
    let exec_id = job_result.job_id.clone();
    let state_clone = state.clone();

    let stored = tokio::task::spawn_blocking(move || {
        let conn = state_clone
            .db
            .lock()
            .map_err(|e| format!("db lock poisoned: {e}"))?;
        result_store::upsert_result(
            &conn,
            &image_id_str,
            Some(&session_id_str),
            &plugin_id_owned,
            Some(&exec_id),
            &metrics_val,
            &artifacts_val,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    Ok(stored)
}

/// Ensures relevant ready plugins have valid cached results for one representative observation.
async fn ensure_plugins_for_observation(
    state: &AppState,
    app: Option<tauri::AppHandle>,
    session_id: Uuid,
    observation: &ImageObservation,
    mask_only: bool,
    readiness: &HashMap<String, bool>,
    summary: &mut OrchestrationSummary,
) {
    let image_id_str = observation.image_id.to_string();
    let existing_runs: Vec<ImagePluginResult> = {
        let state_clone = state.clone();
        let img_id = image_id_str.clone();
        tokio::task::spawn_blocking(move || {
            let Ok(conn) = state_clone.db.lock() else {
                return Vec::new();
            };
            result_store::latest_for_image(&conn, &img_id).unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    };

    // Step 1: Module 4 (rgb-vegetation-detection) -> produces binary vegetation_mask
    let mut m4_mask_path: Option<String> = existing_runs
        .iter()
        .find(|r| r.plugin_id == RGB_VEG_DETECTION_PLUGIN_ID)
        .and_then(existing_mask_path);

    if m4_mask_path.is_some() {
        summary
            .reused
            .push(format!("{RGB_VEG_DETECTION_PLUGIN_ID}:{image_id_str}"));
    } else if readiness
        .get(RGB_VEG_DETECTION_PLUGIN_ID)
        .copied()
        .unwrap_or(false)
    {
        match run_plugin_and_persist(
            state,
            app.clone(),
            RGB_VEG_DETECTION_PLUGIN_ID,
            session_id,
            observation,
            HashMap::new(),
        )
        .await
        {
            Ok(stored) => {
                m4_mask_path = existing_mask_path(&stored);
                summary
                    .executed
                    .push(format!("{RGB_VEG_DETECTION_PLUGIN_ID}:{image_id_str}"));
            }
            Err(err) => {
                summary
                    .skipped
                    .push((RGB_VEG_DETECTION_PLUGIN_ID.to_string(), err));
            }
        }
    }

    // Step 2: Module 5 (vegetation-coverage-analytics) -> consumes Module 4 mask when available
    if has_valid_cached_result(&existing_runs, &image_id_str, VEG_COVERAGE_PLUGIN_ID) {
        summary
            .reused
            .push(format!("{VEG_COVERAGE_PLUGIN_ID}:{image_id_str}"));
    } else if readiness
        .get(VEG_COVERAGE_PLUGIN_ID)
        .copied()
        .unwrap_or(false)
    {
        let mut params = HashMap::new();
        params.insert("grid_size".to_string(), json!(4));
        if let Some(ref mask_path) = m4_mask_path {
            params.insert("mask_source".to_string(), json!("file"));
            params.insert("mask_path".to_string(), json!(mask_path));
        } else {
            params.insert("mask_source".to_string(), json!("auto"));
        }
        match run_plugin_and_persist(
            state,
            app.clone(),
            VEG_COVERAGE_PLUGIN_ID,
            session_id,
            observation,
            params,
        )
        .await
        {
            Ok(_) => {
                summary
                    .executed
                    .push(format!("{VEG_COVERAGE_PLUGIN_ID}:{image_id_str}"));
            }
            Err(err) => {
                summary
                    .skipped
                    .push((VEG_COVERAGE_PLUGIN_ID.to_string(), err));
            }
        }
    }

    if mask_only {
        return;
    }

    // Step 3: Module 8 (rgb-landcover-classification) -> only when ready (ONNX weights present)
    if has_valid_cached_result(&existing_runs, &image_id_str, LAND_COVER_PLUGIN_ID) {
        summary
            .reused
            .push(format!("{LAND_COVER_PLUGIN_ID}:{image_id_str}"));
    } else if readiness
        .get(LAND_COVER_PLUGIN_ID)
        .copied()
        .unwrap_or(false)
    {
        match run_plugin_and_persist(
            state,
            app.clone(),
            LAND_COVER_PLUGIN_ID,
            session_id,
            observation,
            HashMap::new(),
        )
        .await
        {
            Ok(_) => {
                summary
                    .executed
                    .push(format!("{LAND_COVER_PLUGIN_ID}:{image_id_str}"));
            }
            Err(err) => {
                summary
                    .skipped
                    .push((LAND_COVER_PLUGIN_ID.to_string(), err));
            }
        }
    }

    // Step 4: Module 7 (tree-detection-counting) -> only when ready (DeepForest ONNX present, never stub)
    if has_valid_cached_result(&existing_runs, &image_id_str, TREE_DETECTION_PLUGIN_ID) {
        summary
            .reused
            .push(format!("{TREE_DETECTION_PLUGIN_ID}:{image_id_str}"));
    } else if readiness
        .get(TREE_DETECTION_PLUGIN_ID)
        .copied()
        .unwrap_or(false)
    {
        let mut params = HashMap::new();
        params.insert("detector".to_string(), json!("deepforest"));
        match run_plugin_and_persist(
            state,
            app,
            TREE_DETECTION_PLUGIN_ID,
            session_id,
            observation,
            params,
        )
        .await
        {
            Ok(_) => {
                summary
                    .executed
                    .push(format!("{TREE_DETECTION_PLUGIN_ID}:{image_id_str}"));
            }
            Err(err) => {
                summary
                    .skipped
                    .push((TREE_DETECTION_PLUGIN_ID.to_string(), err));
            }
        }
    }
}

/// Computes a readiness lookup map for all Module 10 upstream plugins.
async fn collect_readiness_map(state: &AppState) -> HashMap<String, bool> {
    let registry = state.plugins.read().await;
    MODULE10_PLUGIN_SPECS
        .iter()
        .map(|(plugin_id, role)| {
            let status = evaluate_plugin_readiness(
                plugin_id,
                role,
                registry.plugins.get(*plugin_id),
                &[],
                &[],
                None,
                None,
            );
            ((*plugin_id).to_string(), status.ready)
        })
        .collect()
}

/// Automatically ensures ready Module 2 plugins have run on the representative Before & After
/// observations of a session pair, reusing cached results whenever valid.
pub async fn ensure_plugins_for_session_pair(
    state: &AppState,
    store: &SessionStore,
    app: Option<tauri::AppHandle>,
    before_session_id: Uuid,
    after_session_id: Uuid,
    mask_only: bool,
) -> OrchestrationSummary {
    let mut summary = OrchestrationSummary::default();
    let readiness = collect_readiness_map(state).await;
    if !readiness.values().any(|ready| *ready) {
        return summary;
    }

    let store_clone = store.clone();
    let pair =
        tokio::task::spawn_blocking(move || -> Option<(ImageObservation, ImageObservation)> {
            let (_, before_images, after_images) =
                load_verified_session_pair(&store_clone, before_session_id, after_session_id)
                    .ok()?;
            let before_obs = observations_from_images(&before_images)
                .observations
                .into_iter()
                .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
            let after_obs = observations_from_images(&after_images)
                .observations
                .into_iter()
                .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
            Some((before_obs, after_obs))
        })
        .await
        .ok()
        .flatten();

    let Some((before_obs, after_obs)) = pair else {
        return summary;
    };

    ensure_plugins_for_observation(
        state,
        app.clone(),
        before_session_id,
        &before_obs,
        mask_only,
        &readiness,
        &mut summary,
    )
    .await;
    ensure_plugins_for_observation(
        state,
        app,
        after_session_id,
        &after_obs,
        mask_only,
        &readiness,
        &mut summary,
    )
    .await;

    summary
}

/// Automatically ensures vegetation plugins have run for the two representative dates
/// of an intra-session vegetation comparison (Module 10.3).
pub async fn ensure_plugins_for_intra_session(
    state: &AppState,
    store: &SessionStore,
    app: Option<tauri::AppHandle>,
    session_id: Uuid,
) -> OrchestrationSummary {
    let mut summary = OrchestrationSummary::default();
    let readiness = collect_readiness_map(state).await;
    if !readiness.values().any(|ready| *ready) {
        return summary;
    }

    let store_clone = store.clone();
    let pair =
        tokio::task::spawn_blocking(move || -> Option<(ImageObservation, ImageObservation)> {
            let (_, images) = load_session_with_images(&store_clone, session_id).ok()?;
            let obs = observations_from_images(&images).observations;
            let cmp = latest_before_after(&obs).ok()?;
            Some((cmp.before, cmp.after))
        })
        .await
        .ok()
        .flatten();

    let Some((before_obs, after_obs)) = pair else {
        return summary;
    };

    ensure_plugins_for_observation(
        state,
        app.clone(),
        session_id,
        &before_obs,
        true,
        &readiness,
        &mut summary,
    )
    .await;
    ensure_plugins_for_observation(
        state,
        app,
        session_id,
        &after_obs,
        true,
        &readiness,
        &mut summary,
    )
    .await;

    summary
}

/// Automatically ensures vegetation plugins have run for a user-selected set of sessions.
pub async fn ensure_plugins_for_selected_sessions(
    state: &AppState,
    store: &SessionStore,
    app: Option<tauri::AppHandle>,
    project_id: Uuid,
    session_ids: &[Uuid],
) -> OrchestrationSummary {
    let mut summary = OrchestrationSummary::default();
    let readiness = collect_readiness_map(state).await;
    if !readiness.values().any(|ready| *ready) {
        return summary;
    }

    let store_clone = store.clone();
    let ids = session_ids.to_vec();
    let targets = tokio::task::spawn_blocking(move || -> Vec<(Uuid, ImageObservation)> {
        let sessions = if ids.is_empty() {
            crate::modules::module_10::repositories::list_active_project_sessions(
                &store_clone,
                project_id,
            )
            .unwrap_or_default()
        } else {
            crate::modules::module_10::repositories::list_selected_project_sessions(
                &store_clone,
                project_id,
                &ids,
            )
            .unwrap_or_default()
        };
        sessions
            .into_iter()
            .filter_map(|(sess_id, _, images)| {
                let obs = observations_from_images(&images)
                    .observations
                    .into_iter()
                    .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
                Some((sess_id, obs))
            })
            .collect()
    })
    .await
    .unwrap_or_default();

    for (sess_id, obs) in targets {
        ensure_plugins_for_observation(
            state,
            app.clone(),
            sess_id,
            &obs,
            true,
            &readiness,
            &mut summary,
        )
        .await;
    }

    summary
}
