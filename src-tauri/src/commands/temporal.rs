//! Thin `#[tauri::command]` wrappers for Module 10 (Simple Temporal Change Analysis).
//!
//! All domain orchestration lives in [`crate::modules::module_10::commands`],
//! and heavy image decoding runs off the main WebView thread via `spawn_blocking`.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::modules::module_01::SessionStore;
use crate::modules::module_10::analysis::{
    ChangeMagnitudeEntry, LandCoverChange, SignificantChangeArea, TreeCountChange,
};
use crate::modules::module_10::commands::{
    compare_project_timeline_impl, compare_sessions_impl, detect_change_areas_impl,
    export_comparison_json_impl, get_change_magnitudes as calc_magnitudes, get_change_summary_impl,
    get_land_cover_changes as calc_land_cover, get_observation_periods_impl,
    get_significant_change_areas as calc_significant_areas, get_tree_count_changes as calc_trees,
    get_vegetation_change_impl, SessionComparison, SessionObservationPeriods, TimelineStepSummary,
    VegetationChangeReport,
};
use crate::modules::module_10::comparisons::ComparisonRecord;
use crate::modules::module_10::spatial_change::SpatialChangeReport;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

fn join_err(err: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "TEMPORAL_TASK_JOIN_ERROR".to_string(),
        message: format!("temporal worker task stopped unexpectedly: {err}"),
    }
}

#[tauri::command]
pub fn get_observation_periods(
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
) -> Result<SessionObservationPeriods, CommandError> {
    get_observation_periods_impl(&store, session_id)
}

#[tauri::command]
pub async fn get_vegetation_change(
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
) -> Result<VegetationChangeReport, CommandError> {
    let session_store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        get_vegetation_change_impl(&session_store, session_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub fn get_land_cover_changes(
    before_classes: BTreeMap<String, String>,
    after_classes: BTreeMap<String, String>,
) -> Result<Vec<LandCoverChange>, CommandError> {
    calc_land_cover(before_classes, after_classes)
}

#[tauri::command]
pub fn get_tree_count_changes(
    before_counts: BTreeMap<String, u32>,
    after_counts: BTreeMap<String, u32>,
) -> Result<Vec<TreeCountChange>, CommandError> {
    calc_trees(before_counts, after_counts)
}

#[tauri::command]
pub fn get_change_magnitudes(
    before_values: BTreeMap<String, f64>,
    after_values: BTreeMap<String, f64>,
) -> Result<Vec<ChangeMagnitudeEntry>, CommandError> {
    calc_magnitudes(before_values, after_values)
}

#[tauri::command]
pub fn get_significant_change_areas(
    before_values: BTreeMap<String, f64>,
    after_values: BTreeMap<String, f64>,
    threshold: Option<f64>,
) -> Result<Vec<SignificantChangeArea>, CommandError> {
    calc_significant_areas(before_values, after_values, threshold)
}

#[tauri::command]
pub async fn compare_sessions(
    state: tauri::State<'_, AppState>,
    store: tauri::State<'_, SessionStore>,
    before_session_id: Uuid,
    after_session_id: Uuid,
    threshold: Option<f64>,
) -> Result<SessionComparison, CommandError> {
    let app = state.inner().clone();
    let session_store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        compare_sessions_impl(
            &app,
            &session_store,
            before_session_id,
            after_session_id,
            threshold,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn compare_project_timeline(
    state: tauri::State<'_, AppState>,
    store: tauri::State<'_, SessionStore>,
    project_id: Uuid,
    threshold: Option<f64>,
) -> Result<Vec<TimelineStepSummary>, CommandError> {
    let app = state.inner().clone();
    let session_store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        compare_project_timeline_impl(&app, &session_store, project_id, threshold)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub fn get_change_summary(
    state: tauri::State<'_, AppState>,
    project_id: Uuid,
) -> Result<Vec<ComparisonRecord>, CommandError> {
    get_change_summary_impl(&state, project_id)
}

#[tauri::command]
pub async fn export_comparison_json(
    state: tauri::State<'_, AppState>,
    comparison_id: String,
) -> Result<String, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || export_comparison_json_impl(&app, comparison_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn detect_change_areas(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    session_store: tauri::State<'_, SessionStore>,
    map_store: tauri::State<'_, crate::modules::module_03::MapStore>,
    before_session_id: Uuid,
    after_session_id: Uuid,
    min_area_m2: Option<f64>,
) -> Result<SpatialChangeReport, CommandError> {
    let state_clone = state.inner().clone();
    let session_store_clone = session_store.inner().clone();
    let store = map_store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        detect_change_areas_impl(
            Some(&app),
            &state_clone,
            &session_store_clone,
            Some(&store),
            before_session_id,
            after_session_id,
            min_area_m2,
        )
    })
    .await
    .map_err(join_err)?
}
