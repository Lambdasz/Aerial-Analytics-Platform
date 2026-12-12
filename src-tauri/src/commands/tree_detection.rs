//! Thin Tauri IPC command wrappers for Module 7 (Tree Detection & Counting).
//!
//! All domain validation, density recalculation, persistence, overlay regeneration,
//! and export logic lives in `crate::modules::module_07`.

use tauri::Manager;

use crate::modules::module_07::{
    service_io, SaveTreeReviewRequest, SaveTreeReviewResult, TreeDetectionHardwareStatus,
    TreeDetectionRunDetail, TreeDetectionRunSummary, TreeExportFormat, TreeExportResult,
};
use crate::plugin_manager::error::CommandError;

/// Probes real Module 7 hardware (NVIDIA CUDA vs CPU), Module 2 YAML GPU config,
/// and persistent model cache status.
#[tauri::command]
pub async fn get_tree_detection_status(
    state: tauri::State<'_, crate::AppState>,
) -> Result<TreeDetectionHardwareStatus, CommandError> {
    service_io::probe_tree_detection_status(&state).await
}

/// Lists stored Module 7 runs from SQLite (`plugin_image_result`), optionally scoped by project.
#[tauri::command]
pub async fn list_tree_detection_runs(
    project_id: Option<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<TreeDetectionRunSummary>, CommandError> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db.lock().map_err(|_| CommandError {
            code: "STATE_ERROR".to_string(),
            message: "Database lock poisoned while listing Module 7 runs".to_string(),
        })?;
        service_io::list_tree_detection_runs_db(&conn, project_id.as_deref())
    })
    .await
    .map_err(|e| CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("Failed to join Module 7 run listing task: {e}"),
    })?
}

/// Loads full detections, statistics, timings, overlay image, and review history for one run.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn load_tree_detection_run(
    plugin_output_path: String,
    overlay_path: Option<String>,
    tree_points_path: Option<String>,
    bounds: Option<[f64; 4]>,
    image_id: Option<String>,
    session_id: Option<String>,
    execution_id: Option<String>,
    execution_time_ms: Option<f64>,
) -> Result<TreeDetectionRunDetail, CommandError> {
    tokio::task::spawn_blocking(move || {
        service_io::load_tree_detection_run_from_disk(
            &plugin_output_path,
            overlay_path.as_deref(),
            tree_points_path.as_deref(),
            bounds,
            image_id.as_deref(),
            session_id.as_deref(),
            execution_id.as_deref(),
            execution_time_ms,
        )
    })
    .await
    .map_err(|e| CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("Failed to load Module 7 run: {e}"),
    })?
}

/// Saves manual GUI corrections (removals, edits, additions, density unit), recalculates
/// all tree density metrics, regenerates artifacts/overlay, and syncs SQLite + Map Explorer.
#[tauri::command]
pub async fn save_tree_detection_review(
    request: SaveTreeReviewRequest,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<SaveTreeReviewResult, CommandError> {
    let plugin_bin = service_io::resolve_tree_detection_binary(&state).await;
    let state_clone = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        service_io::save_tree_detection_review_impl(Some(&app), &state_clone, plugin_bin, request)
    })
    .await
    .map_err(|e| CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("Failed to save Module 7 review corrections: {e}"),
    })?
}

/// Exports current/reviewed Module 7 detections and metrics as GeoJSON, JSON, or CSV.
#[tauri::command]
pub async fn export_tree_detection_results(
    plugin_output_path: String,
    format: TreeExportFormat,
    destination_path: Option<String>,
    preview_only: Option<bool>,
    app: tauri::AppHandle,
) -> Result<TreeExportResult, CommandError> {
    let preview = preview_only.unwrap_or(false);
    let default_dir = app.path().download_dir().ok();
    tokio::task::spawn_blocking(move || {
        service_io::export_tree_detection_results_impl(
            &plugin_output_path,
            format,
            destination_path.as_deref(),
            default_dir.as_deref(),
            preview,
        )
    })
    .await
    .map_err(|e| CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("Failed to export Module 7 results: {e}"),
    })?
}
