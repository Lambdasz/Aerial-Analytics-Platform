#![allow(dead_code)]

//! Domain command entry points for Simple Temporal Change Analysis (Module 10).
//!
//! Thin `#[tauri::command]` wrappers live in `crate::commands::temporal`.

use std::collections::BTreeMap;

use crate::modules::module_10::analysis::{
    calculate_change_magnitudes, calculate_tree_count_changes, detect_significant_change_areas,
    identify_land_cover_changes, ChangeMagnitudeEntry, LandCoverChange, SignificantChangeArea,
    TreeCountChange, DEFAULT_SIGNIFICANCE_THRESHOLD,
};
pub use crate::modules::module_10::models::comparison::{
    MultiPeriodReport, MultiPeriodSnapshot, SessionComparison, SessionObservationPeriods,
    TimelineStepSummary, VegetationChangeReport,
};
pub use crate::modules::module_10::services::comparison_service::{
    analyze_vegetation_change, build_spatial_contract_payload, compare_project_timeline_impl,
    compare_selected_periods_impl, compare_sessions_impl, detect_change_areas_impl,
    export_comparison_csv_impl, export_comparison_json_impl, export_comparison_report_html_impl,
    get_change_summary_impl, get_observation_periods_impl, get_vegetation_change_impl,
    summarize_observations,
};
pub use crate::modules::module_10::services::plugin_orchestrator::{
    ensure_plugins_for_intra_session, ensure_plugins_for_selected_sessions,
    ensure_plugins_for_session_pair, get_temporal_plugin_status_impl, TemporalPluginItemStatus,
    TemporalPluginStatusReport,
};
use crate::plugin_manager::error::CommandError;

/// Lists the land-cover class changes between two sets of locations.
pub fn get_land_cover_changes(
    before_classes: BTreeMap<String, String>,
    after_classes: BTreeMap<String, String>,
) -> Result<Vec<LandCoverChange>, CommandError> {
    identify_land_cover_changes(&before_classes, &after_classes).map_err(CommandError::from)
}

/// Lists the tree count changes between two sets of locations.
pub fn get_tree_count_changes(
    before_counts: BTreeMap<String, u32>,
    after_counts: BTreeMap<String, u32>,
) -> Result<Vec<TreeCountChange>, CommandError> {
    calculate_tree_count_changes(&before_counts, &after_counts).map_err(CommandError::from)
}

/// Computes the change magnitude at every location.
pub fn get_change_magnitudes(
    before_values: BTreeMap<String, f64>,
    after_values: BTreeMap<String, f64>,
) -> Result<Vec<ChangeMagnitudeEntry>, CommandError> {
    calculate_change_magnitudes(&before_values, &after_values).map_err(CommandError::from)
}

/// Lists the locations whose change passes the significance threshold.
pub fn get_significant_change_areas(
    before_values: BTreeMap<String, f64>,
    after_values: BTreeMap<String, f64>,
    threshold: Option<f64>,
) -> Result<Vec<SignificantChangeArea>, CommandError> {
    detect_significant_change_areas(
        &before_values,
        &after_values,
        threshold.unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD),
    )
    .map_err(CommandError::from)
}
