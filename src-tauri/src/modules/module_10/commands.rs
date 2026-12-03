#![allow(dead_code)]

//! Domain orchestration for Simple Temporal Change Analysis (Module 10).
//!
//! Bridges persisted Module 1.4 (`Session` + `Image`), Module 2 (`plugin_image_result`),
//! and Module 9 (`plot` + `plot_indicator`) data to Module 10's pure functional core,
//! and produces outputs for Module 3.4 (`SpatialResultPayload` / `LayerPayload`) and
//! Module 11.5 (`TemporalChangeResult` + `ComparisonRecord`).
//!
//! Thin `#[tauri::command]` wrappers live in [`crate::commands::temporal`].

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

use crate::models::Image;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::flight_session;
use crate::modules::module_09::{indicators as plot_indicators, plots as plot_store};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store;
use crate::AppState;

use super::aggregator::{
    build_session_snapshot, intersect_location_maps, load_zonation_from_artifacts,
    SessionPluginSnapshot,
};
use super::analysis::{
    assess_spatial_comparability, calculate_change_magnitudes, calculate_tree_count_changes,
    calculate_vegetation_change, classify_change_magnitude, compare_before_after,
    consecutive_windows, detect_significant_change_areas, group_by_acquisition_date,
    identify_land_cover_changes, latest_before_after, summarize_land_cover_transitions,
    summarize_magnitudes, summarize_tree_count_changes, ChangeMagnitudeEntry, ImageObservation,
    LandCoverChange, LandCoverSummary, MagnitudeSummary, ObservationPeriod, SignificantChangeArea,
    SpatialComparability, TemporalChangeError, TreeCountChange, TreeCountSummary,
    VegetationCoverageChange, DEFAULT_SIGNIFICANCE_THRESHOLD,
};
use super::comparisons::{
    get_comparison, insert_comparison, list_comparisons, magnitude_level_name, ComparisonRecord,
    NewComparison,
};
use super::coverage::{coverage_from_image_path, CoverageError, VegetationCoverage};
use super::functions::{
    get_change_area_result, get_temporal_change_result, SpatialResultItem, SpatialResultPayload,
    TemporalChangeResult,
};
use super::observations::{observations_from_images, ObservationCollection, SkippedImage};
use super::spatial_change::{
    bounds_for_observation, build_report, mask_from_image, mask_from_png, SpatialChangeError,
    SpatialChangeReport, VegetationMask,
};
use super::visualization::{
    build_change_visualization, describe_analytical_results, AnalysisSummary, ChangeVisualization,
};

/// Maximum GPS center distance (metres) considered the same survey site.
const MAX_COMPARABLE_SITE_DISTANCE_M: f64 = 5_000.0;

fn lock_err(e: impl std::fmt::Display) -> CommandError {
    SessionError::LockPoisoned(e.to_string()).into()
}

impl From<TemporalChangeError> for CommandError {
    fn from(error: TemporalChangeError) -> Self {
        Self {
            code: "TEMPORAL_ANALYSIS_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}

/// 10.1 Multi-Date Image Management: a session's images grouped per date.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionObservationPeriods {
    pub session_id: Uuid,
    pub periods: Vec<ObservationPeriod>,
    pub skipped: Vec<SkippedImage>,
}

/// Pure part of `get_observation_periods`.
pub fn summarize_observations(session_id: Uuid, images: &[Image]) -> SessionObservationPeriods {
    let ObservationCollection {
        observations,
        skipped,
    } = observations_from_images(images);

    SessionObservationPeriods {
        session_id,
        periods: group_by_acquisition_date(&observations),
        skipped,
    }
}

pub fn get_observation_periods_impl(
    state: &AppState,
    session_id: Uuid,
) -> Result<SessionObservationPeriods, CommandError> {
    let images = {
        let conn = state.db.lock().map_err(lock_err)?;
        flight_session::get_images_by_session(&conn, session_id)?
    };

    Ok(summarize_observations(session_id, &images))
}

/// 10.3 Vegetation coverage change within a single multi-date session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VegetationChangeReport {
    pub before: ImageObservation,
    pub after: ImageObservation,
    pub interval_days: i64,
    pub spatial_comparability: SpatialComparability,
    pub before_coverage: VegetationCoverage,
    pub after_coverage: VegetationCoverage,
    pub change: VegetationCoverageChange,
}

#[derive(Debug, Error)]
pub enum VegetationAnalysisError {
    #[error(transparent)]
    Temporal(#[from] TemporalChangeError),

    #[error(transparent)]
    Coverage(#[from] CoverageError),
}

impl VegetationAnalysisError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Temporal(_) => "TEMPORAL_ANALYSIS_ERROR",
            Self::Coverage(_) => "VEGETATION_COVERAGE_ERROR",
        }
    }

    pub fn into_command_error(self) -> CommandError {
        CommandError {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}

pub fn analyze_vegetation_change(
    observations: &[ImageObservation],
) -> Result<VegetationChangeReport, VegetationAnalysisError> {
    let comparison = latest_before_after(observations)?;
    let spatial_comparability = assess_spatial_comparability(
        &comparison.before,
        &comparison.after,
        MAX_COMPARABLE_SITE_DISTANCE_M,
    );

    let before_coverage = coverage_from_image_path(Path::new(&comparison.before.file_path))?;
    let after_coverage = coverage_from_image_path(Path::new(&comparison.after.file_path))?;
    let change = calculate_vegetation_change(
        before_coverage.coverage_percent,
        after_coverage.coverage_percent,
    )?;

    Ok(VegetationChangeReport {
        before: comparison.before,
        after: comparison.after,
        interval_days: comparison.interval_days,
        spatial_comparability,
        before_coverage,
        after_coverage,
        change,
    })
}

pub fn get_vegetation_change_impl(
    state: &AppState,
    session_id: Uuid,
) -> Result<VegetationChangeReport, CommandError> {
    let images = {
        let conn = state.db.lock().map_err(lock_err)?;
        flight_session::get_images_by_session(&conn, session_id)?
    };

    let observations = observations_from_images(&images).observations;
    analyze_vegetation_change(&observations).map_err(VegetationAnalysisError::into_command_error)
}

pub fn get_land_cover_changes(
    before_classes: BTreeMap<String, String>,
    after_classes: BTreeMap<String, String>,
) -> Result<Vec<LandCoverChange>, CommandError> {
    identify_land_cover_changes(&before_classes, &after_classes).map_err(CommandError::from)
}

pub fn get_tree_count_changes(
    before_counts: BTreeMap<String, u32>,
    after_counts: BTreeMap<String, u32>,
) -> Result<Vec<TreeCountChange>, CommandError> {
    calculate_tree_count_changes(&before_counts, &after_counts).map_err(CommandError::from)
}

pub fn get_change_magnitudes(
    before_values: BTreeMap<String, f64>,
    after_values: BTreeMap<String, f64>,
) -> Result<Vec<ChangeMagnitudeEntry>, CommandError> {
    calculate_change_magnitudes(&before_values, &after_values).map_err(CommandError::from)
}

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

/// Complete cross-session comparison result (M10.1–M10.8 + Module 11.5 contract).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionComparison {
    pub comparison_id: String,
    pub before: ImageObservation,
    pub after: ImageObservation,
    pub interval_days: i64,
    pub spatial_comparability: SpatialComparability,
    pub before_coverage: VegetationCoverage,
    pub after_coverage: VegetationCoverage,
    pub change: VegetationCoverageChange,
    pub magnitude: f64,
    pub magnitude_level: String,
    pub significance_threshold: f64,
    pub before_coverage_source: String,
    pub after_coverage_source: String,
    pub contributing_plugins: Vec<String>,
    pub land_cover_available: bool,
    pub land_cover_changes: Vec<LandCoverChange>,
    pub land_cover_summary: LandCoverSummary,
    pub tree_count_available: bool,
    pub tree_count_changes: Vec<TreeCountChange>,
    pub tree_count_summary: TreeCountSummary,
    pub location_magnitudes: Vec<SignificantChangeArea>,
    pub magnitude_summary: MagnitudeSummary,
    pub unmatched_locations: Vec<String>,
    pub skipped_images: Vec<SkippedImage>,
    pub visualization: ChangeVisualization,
    pub temporal_change_result: TemporalChangeResult,
    pub summary: AnalysisSummary,
}

/// One consecutive step in a multi-session project timeline.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStepSummary {
    pub before_session_id: String,
    pub before_session_name: String,
    pub after_session_id: String,
    pub after_session_name: String,
    pub before_date: String,
    pub after_date: String,
    pub interval_days: i64,
    pub before_coverage_percent: f64,
    pub after_coverage_percent: f64,
    pub delta: f64,
    pub magnitude: f64,
    pub magnitude_level: String,
    pub significant: bool,
    pub before_source: String,
    pub after_source: String,
}

fn coverage_for(
    state: &AppState,
    observation: &ImageObservation,
) -> Result<(VegetationCoverage, String), CommandError> {
    let stored = {
        let conn = state.db.lock().map_err(lock_err)?;
        result_store::latest_metric(
            &conn,
            &observation.image_id.to_string(),
            &[
                "coverage_percentage",
                "vegetation_coverage_pct",
                "vegetation_pct",
            ],
        )
        .ok()
        .flatten()
    };
    if let Some((percent, plugin_id)) = stored {
        return Ok((
            VegetationCoverage {
                sampled_pixels: 0,
                vegetation_pixels: 0,
                coverage_percent: percent.clamp(0.0, 100.0),
            },
            format!("plugin:{plugin_id}"),
        ));
    }
    let coverage =
        coverage_from_image_path(Path::new(&observation.file_path)).map_err(|error| {
            CommandError {
                code: "VEGETATION_COVERAGE_ERROR".to_string(),
                message: error.to_string(),
            }
        })?;
    Ok((coverage, "builtin:exg".to_string()))
}

fn mask_for(
    state: &AppState,
    observation: &ImageObservation,
    bounds: [f64; 4],
) -> Result<(VegetationMask, String), CommandError> {
    let artifact = {
        let conn = state.db.lock().map_err(lock_err)?;
        result_store::latest_artifact(
            &conn,
            &observation.image_id.to_string(),
            &["vegetation_mask", "mask_image", "mask_raster"],
            "image/",
        )
        .ok()
        .flatten()
    };
    if let Some(path) = artifact {
        if let Ok(mask) = mask_from_png(Path::new(&path), bounds) {
            return Ok((mask, format!("plugin-mask:{path}")));
        }
    }
    let mask = mask_from_image(Path::new(&observation.file_path), bounds).map_err(spatial_error)?;
    Ok((mask, "builtin:exg".to_string()))
}

fn load_session_snapshot(
    state: &AppState,
    project_id: &str,
    session_id: Uuid,
    images: &[Image],
) -> Result<SessionPluginSnapshot, CommandError> {
    let (runs, plots, indicators) = {
        let conn = state.db.lock().map_err(lock_err)?;
        let runs: Vec<result_store::ImagePluginResult> = images
            .iter()
            .filter_map(|img| result_store::latest_for_image(&conn, &img.id.to_string()).ok())
            .flatten()
            .collect();
        let plots = plot_store::list_plots(&conn, Some(project_id)).unwrap_or_default();
        let indicators =
            plot_indicators::list_indicators(&conn, None, Some(project_id)).unwrap_or_default();
        (runs, plots, indicators)
    };

    let zonation = load_zonation_from_artifacts(&runs);
    Ok(build_session_snapshot(
        &session_id.to_string(),
        &runs,
        &plots,
        &indicators,
        zonation,
    ))
}

/// Runs a full before/after comparison between two sessions (M10.1–M10.8).
pub fn compare_sessions_impl(
    state: &AppState,
    before_session_id: Uuid,
    after_session_id: Uuid,
    threshold: Option<f64>,
) -> Result<SessionComparison, CommandError> {
    let threshold_val = threshold.unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD);

    let (project_id, before_images, after_images) = {
        let conn = state.db.lock().map_err(lock_err)?;
        let before_session = flight_session::get_session(&conn, before_session_id)?;
        let after_session = flight_session::get_session(&conn, after_session_id)?;
        let before_images = flight_session::get_images_by_session(&conn, before_session_id)?;
        let after_images = flight_session::get_images_by_session(&conn, after_session_id)?;
        if before_session.project_id != after_session.project_id {
            return Err(CommandError {
                code: "TEMPORAL_SESSION_MISMATCH".to_string(),
                message: "Both sessions must belong to the same project.".to_string(),
            });
        }
        (
            before_session.project_id.to_string(),
            before_images,
            after_images,
        )
    };

    let before_collection = observations_from_images(&before_images);
    let after_collection = observations_from_images(&after_images);

    let skipped_images: Vec<SkippedImage> = before_collection
        .skipped
        .into_iter()
        .chain(after_collection.skipped)
        .collect();

    let latest_of = |obs: Vec<ImageObservation>,
                     label: &str|
     -> Result<ImageObservation, CommandError> {
        obs.into_iter()
            .max_by(|left, right| left.captured_at.cmp(&right.captured_at))
            .ok_or_else(|| CommandError {
                code: "TEMPORAL_NO_DATED_IMAGES".to_string(),
                message: format!(
                    "The {label} session contains no analysis-ready images with an EXIF capture timestamp."
                ),
            })
    };

    let before = latest_of(before_collection.observations, "baseline")?;
    let after = latest_of(after_collection.observations, "target")?;
    let comparison = compare_before_after(before, after).map_err(CommandError::from)?;
    let spatial_comparability = assess_spatial_comparability(
        &comparison.before,
        &comparison.after,
        MAX_COMPARABLE_SITE_DISTANCE_M,
    );

    let (before_coverage, before_coverage_source) = coverage_for(state, &comparison.before)?;
    let (after_coverage, after_coverage_source) = coverage_for(state, &comparison.after)?;
    let change = calculate_vegetation_change(
        before_coverage.coverage_percent,
        after_coverage.coverage_percent,
    )
    .map_err(CommandError::from)?;
    let magnitude = (change.change.abs() * 100.0).round() / 100.0;
    let level = classify_change_magnitude(magnitude).map_err(CommandError::from)?;

    // Read stored upstream plugin & plot metrics (Modules 2, 5.1, 7, 8.1, 9).
    let before_snap = load_session_snapshot(state, &project_id, before_session_id, &before_images)?;
    let after_snap = load_session_snapshot(state, &project_id, after_session_id, &after_images)?;

    let contributing_plugins: Vec<String> = before_snap
        .contributing_plugins
        .iter()
        .chain(&after_snap.contributing_plugins)
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    // M10.4 Land-Cover Change (only when Module 8.1 / plot classes exist for both sessions).
    let (shared_lc_before, shared_lc_after, unmatched_lc) = intersect_location_maps(
        &before_snap.land_cover_by_location,
        &after_snap.land_cover_by_location,
    );
    let land_cover_available = !shared_lc_before.is_empty();
    let land_cover_changes = if land_cover_available {
        identify_land_cover_changes(&shared_lc_before, &shared_lc_after)
            .map_err(CommandError::from)?
    } else {
        Vec::new()
    };
    let land_cover_summary = summarize_land_cover_transitions(&land_cover_changes);

    // M10.5 Tree Count Change (only when Module 7 / plot counts exist for both sessions).
    let (shared_tree_before, shared_tree_after, unmatched_tree) = intersect_location_maps(
        &before_snap.tree_count_by_location,
        &after_snap.tree_count_by_location,
    );
    let tree_count_available = !shared_tree_before.is_empty();
    let tree_count_changes = if tree_count_available {
        calculate_tree_count_changes(&shared_tree_before, &shared_tree_after)
            .map_err(CommandError::from)?
    } else {
        Vec::new()
    };
    let tree_count_summary = summarize_tree_count_changes(&tree_count_changes);

    // M10.6 & M10.7 Per-location change magnitude & thresholded areas.
    let (mut shared_veg_before, mut shared_veg_after, unmatched_veg) = intersect_location_maps(
        &before_snap.vegetation_by_location,
        &after_snap.vegetation_by_location,
    );
    if shared_veg_before.is_empty() {
        shared_veg_before.insert("Session Footprint".to_string(), change.before);
        shared_veg_after.insert("Session Footprint".to_string(), change.after);
    }
    let location_magnitudes =
        detect_significant_change_areas(&shared_veg_before, &shared_veg_after, threshold_val)
            .map_err(CommandError::from)?;
    let raw_magnitudes: Vec<ChangeMagnitudeEntry> = location_magnitudes
        .iter()
        .map(|entry| entry.change.clone())
        .collect();
    let magnitude_summary = summarize_magnitudes(&raw_magnitudes);

    let unmatched_locations: Vec<String> = unmatched_lc
        .into_iter()
        .chain(unmatched_tree)
        .chain(unmatched_veg)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    // M10.8 Visualization & Module 11.5 Contract (`TemporalChangeResult` + `ComparisonRecord`).
    let visualization = build_change_visualization(
        comparison.before.file_path.clone(),
        comparison.after.file_path.clone(),
        land_cover_changes.clone(),
        tree_count_changes.clone(),
        Some(change),
    );
    let transition_json = serde_json::to_value(&land_cover_summary.transitions)
        .unwrap_or_else(|_| serde_json::json!({}));
    let tree_delta_i32 = i32::try_from(tree_count_summary.net_change).unwrap_or(0);
    let temporal_change_result =
        get_temporal_change_result(change.to_contract_json(), transition_json, tree_delta_i32);
    let summary =
        describe_analytical_results(&land_cover_changes, &tree_count_changes, Some(change));

    let stored = {
        let conn = state.db.lock().map_err(lock_err)?;
        insert_comparison(
            &conn,
            &NewComparison {
                project_id: Some(project_id),
                before_session_id: before_session_id.to_string(),
                after_session_id: after_session_id.to_string(),
                before_image_id: comparison.before.image_id.to_string(),
                after_image_id: comparison.after.image_id.to_string(),
                before_date: comparison.before.acquisition_date().to_string(),
                after_date: comparison.after.acquisition_date().to_string(),
                interval_days: comparison.interval_days,
                metric: "vegetation_coverage_percent".to_string(),
                before_value: change.before,
                after_value: change.after,
                delta: change.change,
                magnitude,
                magnitude_level: magnitude_level_name(level).to_string(),
            },
        )
        .map_err(|error| CommandError {
            code: "TEMPORAL_STORAGE_ERROR".to_string(),
            message: error.to_string(),
        })?
    };

    Ok(SessionComparison {
        comparison_id: stored.id,
        before: comparison.before,
        after: comparison.after,
        interval_days: comparison.interval_days,
        spatial_comparability,
        before_coverage,
        after_coverage,
        change,
        magnitude,
        magnitude_level: magnitude_level_name(level).to_string(),
        significance_threshold: threshold_val,
        before_coverage_source,
        after_coverage_source,
        contributing_plugins,
        land_cover_available,
        land_cover_changes,
        land_cover_summary,
        tree_count_available,
        tree_count_changes,
        tree_count_summary,
        location_magnitudes,
        magnitude_summary,
        unmatched_locations,
        skipped_images,
        visualization,
        temporal_change_result,
        summary,
    })
}

/// Multi-period sequential comparison across all active dated sessions of a project,
/// powered by [`consecutive_windows`].
pub fn compare_project_timeline_impl(
    state: &AppState,
    project_id: Uuid,
    threshold: Option<f64>,
) -> Result<Vec<TimelineStepSummary>, CommandError> {
    let threshold_val = threshold
        .map(|t| {
            if !t.is_finite() || t < 0.0 {
                Err(TemporalChangeError::NegativeThreshold { value: t })
            } else {
                Ok(t)
            }
        })
        .transpose()
        .map_err(CommandError::from)?
        .unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD);

    let session_observations: Vec<(Uuid, String, ImageObservation)> = {
        let conn = state.db.lock().map_err(lock_err)?;
        let mut stmt = conn
            .prepare("SELECT id, name FROM session WHERE project_id = ?1 AND status = 'active'")
            .map_err(|e| CommandError {
                code: "TEMPORAL_STORAGE_ERROR".to_string(),
                message: e.to_string(),
            })?;
        let active_sessions: Vec<(Uuid, String)> = stmt
            .query_map([project_id.to_string()], |row| {
                let id_str: String = row.get(0)?;
                let name: String = row.get(1)?;
                Ok((id_str, name))
            })
            .map_err(|e| CommandError {
                code: "TEMPORAL_STORAGE_ERROR".to_string(),
                message: e.to_string(),
            })?
            .filter_map(|row| {
                let (id_str, name) = row.ok()?;
                let id = Uuid::parse_str(&id_str).ok()?;
                Some((id, name))
            })
            .collect();
        let mut dated = Vec::new();
        for (sess_id, sess_name) in active_sessions {
            let images = flight_session::get_images_by_session(&conn, sess_id)?;
            if let Some(obs) = observations_from_images(&images)
                .observations
                .into_iter()
                .max_by(|a, b| a.captured_at.cmp(&b.captured_at))
            {
                dated.push((sess_id, sess_name, obs));
            }
        }
        dated
    };

    let mut ordered = session_observations;
    ordered.sort_by_key(|a| (a.2.captured_at, a.0));

    if ordered.len() < 2 {
        return Ok(Vec::new());
    }

    consecutive_windows(&ordered)
        .filter_map(|(earlier, later)| {
            // Skip pairs captured at the exact same timestamp.
            if later.2.captured_at <= earlier.2.captured_at {
                return None;
            }
            Some((earlier, later))
        })
        .map(|((b_id, b_name, b_obs), (a_id, a_name, a_obs))| {
            let pair =
                compare_before_after(b_obs.clone(), a_obs.clone()).map_err(CommandError::from)?;
            let (b_cov, b_src) = coverage_for(state, &pair.before)?;
            let (a_cov, a_src) = coverage_for(state, &pair.after)?;
            let veg_change =
                calculate_vegetation_change(b_cov.coverage_percent, a_cov.coverage_percent)
                    .map_err(CommandError::from)?;
            let mag = (veg_change.change.abs() * 100.0).round() / 100.0;
            let lvl = classify_change_magnitude(mag).map_err(CommandError::from)?;

            Ok(TimelineStepSummary {
                before_session_id: b_id.to_string(),
                before_session_name: b_name.clone(),
                after_session_id: a_id.to_string(),
                after_session_name: a_name.clone(),
                before_date: pair.before.acquisition_date().to_string(),
                after_date: pair.after.acquisition_date().to_string(),
                interval_days: pair.interval_days,
                before_coverage_percent: veg_change.before,
                after_coverage_percent: veg_change.after,
                delta: veg_change.change,
                magnitude: mag,
                magnitude_level: magnitude_level_name(lvl).to_string(),
                significant: mag >= threshold_val,
                before_source: b_src,
                after_source: a_src,
            })
        })
        .collect()
}

pub fn export_comparison_json_impl(
    state: &AppState,
    comparison_id: String,
) -> Result<String, CommandError> {
    let record = {
        let conn = state.db.lock().map_err(lock_err)?;
        get_comparison(&conn, &comparison_id)
            .map_err(|error| CommandError {
                code: "TEMPORAL_STORAGE_ERROR".to_string(),
                message: error.to_string(),
            })?
            .ok_or_else(|| CommandError {
                code: "TEMPORAL_COMPARISON_NOT_FOUND".to_string(),
                message: format!("comparison '{comparison_id}' not found"),
            })?
    };

    let change = VegetationCoverageChange {
        before: record.before_value,
        after: record.after_value,
        change: record.delta,
    };
    let summary = describe_analytical_results(&[], &[], Some(change));
    let temporal_contract =
        get_temporal_change_result(change.to_contract_json(), serde_json::json!({}), 0);
    let payload = serde_json::json!({
        "comparison_id": record.id,
        "metric": record.metric,
        "project_id": record.project_id,
        "before_session_id": record.before_session_id,
        "after_session_id": record.after_session_id,
        "before_image_id": record.before_image_id,
        "after_image_id": record.after_image_id,
        "before_date": record.before_date,
        "after_date": record.after_date,
        "interval_days": record.interval_days,
        "before": record.before_value,
        "after": record.after_value,
        "delta": record.delta,
        "magnitude": record.magnitude,
        "magnitude_level": record.magnitude_level,
        "created_at": record.created_at,
        "summary": summary,
        "contract": change.to_contract_json(),
        "temporal_change_result": temporal_contract,
    });

    let exports = crate::modules::module_03::state::get_global_state()
        .storage_dir
        .join("exports");
    std::fs::create_dir_all(&exports).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("cannot create '{}': {error}", exports.display()),
    })?;
    let path = exports.join(format!("temporal_comparison_{}.json", record.id));
    let text = serde_json::to_string_pretty(&payload).map_err(|error| CommandError {
        code: "SERIALIZATION_ERROR".to_string(),
        message: error.to_string(),
    })?;
    std::fs::write(&path, text).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("cannot write '{}': {error}", path.display()),
    })?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn get_change_summary_impl(
    state: &AppState,
    project_id: Uuid,
) -> Result<Vec<ComparisonRecord>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    list_comparisons(&conn, Some(&project_id.to_string()), 50).map_err(|error| CommandError {
        code: "TEMPORAL_STORAGE_ERROR".to_string(),
        message: error.to_string(),
    })
}

/// Builds the canonical M10.7 → M3.4 [`SpatialResultPayload`] from a [`SpatialChangeReport`]. Pure.
pub fn build_spatial_contract_payload(report: &SpatialChangeReport) -> SpatialResultPayload {
    let items: Vec<SpatialResultItem> = report
        .features
        .iter()
        .map(|feature| {
            let [min_lon, min_lat, max_lon, max_lat] = feature.bbox;
            SpatialResultItem {
                source: report.layer_id.clone(),
                geometry: serde_json::json!({
                    "type": "Polygon",
                    "coordinates": [[
                        [min_lon, min_lat],
                        [max_lon, min_lat],
                        [max_lon, max_lat],
                        [min_lon, max_lat],
                        [min_lon, min_lat],
                    ]]
                }),
                properties: serde_json::json!({
                    "change_type": feature.change_type,
                    "area_m2": feature.area_m2.round(),
                    "pixels": feature.pixels,
                }),
            }
        })
        .collect();

    get_change_area_result(report.layer_id.clone(), report.layer_name.clone(), items)
}

pub fn detect_change_areas_impl(
    app: Option<&tauri::AppHandle>,
    state: &AppState,
    before_session_id: Uuid,
    after_session_id: Uuid,
    min_area_m2: Option<f64>,
) -> Result<SpatialChangeReport, CommandError> {
    use crate::modules::module_03::sp_result::types::{
        FieldDef, LayerDisplayMode, LayerPayload, SpatialGeometry, SpatialProperties, SpatialResult,
    };
    let _ = &state;
    use tauri::Emitter;

    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;

    let latest_image = |session_id: Uuid| -> Result<Image, CommandError> {
        let conn = state.db.lock().map_err(lock_err)?;
        let images = flight_session::get_images_by_session(&conn, session_id)?;
        observations_from_images(&images)
            .observations
            .into_iter()
            .max_by(|left, right| left.captured_at.cmp(&right.captured_at))
            .map(|observation| (observation.image_id, observation.captured_at))
            .and_then(|(image_id, _)| images.into_iter().find(|image| image.id == image_id))
            .ok_or_else(|| CommandError {
                code: "TEMPORAL_NO_DATED_IMAGES".to_string(),
                message: "A session has no analysis-ready image with a capture timestamp."
                    .to_string(),
            })
    };

    let observations_for = |image: &Image| -> Result<ImageObservation, CommandError> {
        observations_from_images(std::slice::from_ref(image))
            .observations
            .into_iter()
            .next()
            .ok_or_else(|| CommandError {
                code: "TEMPORAL_NO_DATED_IMAGES".to_string(),
                message: "Image has no EXIF capture timestamp.".to_string(),
            })
    };

    let before_image = latest_image(before_session_id)?;
    let after_image = latest_image(after_session_id)?;
    let before = observations_for(&before_image)?;
    let after = observations_for(&after_image)?;
    let comparison = compare_before_after(before, after).map_err(CommandError::from)?;

    let bounds_of = |observation: &ImageObservation| -> Result<[f64; 4], CommandError> {
        bounds_for_observation(observation).ok_or_else(|| CommandError {
            code: "TEMPORAL_MISSING_GEOREFERENCE".to_string(),
            message: format!(
                "'{}' requires GPS coordinates, altitude, and pixel dimensions for spatial change detection.",
                Path::new(&observation.file_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&observation.file_path)
            ),
        })
    };
    let before_bounds = bounds_of(&comparison.before)?;
    let after_bounds = bounds_of(&comparison.after)?;

    let (before_mask, before_mask_source) = mask_for(state, &comparison.before, before_bounds)?;
    let (after_mask, after_mask_source) = mask_for(state, &comparison.after, after_bounds)?;

    let provisional = build_report(
        &before_mask,
        &after_mask,
        min_area_m2.unwrap_or(10.0),
        "rendah".to_string(),
        String::new(),
        String::new(),
    )
    .map_err(spatial_error)?;
    let level = classify_change_magnitude(provisional.changed_fraction_percent)
        .map_err(CommandError::from)?;

    let short = |id: Uuid| id.to_string().replace('-', "")[..8].to_string();
    let layer_id = format!(
        "temporal_{}_{}",
        short(before_session_id),
        short(after_session_id)
    );
    let layer_name = format!(
        "Temporal Change {} → {}",
        comparison.before.acquisition_date(),
        comparison.after.acquisition_date()
    );
    let mut report = build_report(
        &before_mask,
        &after_mask,
        min_area_m2.unwrap_or(10.0),
        magnitude_level_name(level).to_string(),
        layer_id.clone(),
        layer_name.clone(),
    )
    .map_err(spatial_error)?;
    report.before_mask_source = before_mask_source;
    report.after_mask_source = after_mask_source;

    // Exercise the M10.7 -> M3.4 contract DTO and publish to Module 3's spatial store.
    let contract_payload = build_spatial_contract_payload(&report);
    let features: Vec<SpatialResult> = contract_payload
        .spatial_results
        .into_iter()
        .filter_map(|item| {
            let coords = item
                .geometry
                .get("coordinates")?
                .as_array()?
                .iter()
                .map(|ring| {
                    ring.as_array()
                        .unwrap_or(&Vec::new())
                        .iter()
                        .filter_map(|pt| {
                            let arr = pt.as_array()?;
                            Some(vec![arr.first()?.as_f64()?, arr.get(1)?.as_f64()?])
                        })
                        .collect()
                })
                .collect();
            let props = item.properties.as_object()?.clone();
            Some(SpatialResult {
                source: item.source,
                geometry: SpatialGeometry::Polygon {
                    coordinates: coords,
                },
                properties: SpatialProperties::Generic(props),
                image_url: None,
                edited_fields: None,
                extra: serde_json::Map::new(),
            })
        })
        .collect();

    if !features.is_empty() {
        let fields = vec![
            FieldDef {
                key: "change_type".into(),
                label: "Change".into(),
                unit: None,
                visible: true,
                custom: false,
                kind: Some("text".into()),
            },
            FieldDef {
                key: "area_m2".into(),
                label: "Area".into(),
                unit: Some("m²".into()),
                visible: true,
                custom: false,
                kind: Some("number".into()),
            },
        ];
        let payload = LayerPayload {
            layer_id,
            layer_name,
            display_preference: LayerDisplayMode::Polygon {
                color: "#b42318".to_string(),
                opacity: 0.45,
                image_url: None,
                fields: Some(fields),
            },
            spatial_results: features,
            updated_at: Some(chrono::Utc::now().to_rfc3339()),
            concurrency_token: None,
            extra: serde_json::Map::new(),
        };
        if let Ok(saved) = crate::modules::module_03::db_io::with_db_connection(state, |conn| {
            crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(conn, &payload)
                .map(|()| payload)
        }) {
            if let Some(handle) = app {
                let _ = handle.emit("spatial_result:saved", &saved);
            }
        }
    }

    Ok(report)
}

fn spatial_error(error: SpatialChangeError) -> CommandError {
    CommandError {
        code: "TEMPORAL_SPATIAL_ERROR".to_string(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use chrono::{NaiveDate, NaiveDateTime};
    use image::{Rgb, RgbImage};

    use super::*;
    use crate::modules::module_10::analysis::{MagnitudeLevel, TreeCountDirection};

    fn at(day: u32, hour: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 2, day)
            .and_then(|date| date.and_hms_opt(hour, 0, 0))
            .expect("tanggal uji harus valid")
    }

    fn coverage_image(dir: &Path, name: &str, green: u32) -> PathBuf {
        let mut image = RgbImage::new(4, 1);
        for x in 0..4 {
            let color = if x < green {
                Rgb([0, 200, 0])
            } else {
                Rgb([200, 0, 0])
            };
            image.put_pixel(x, 0, color);
        }

        let path = dir.join(name);
        image.save(&path).expect("citra uji tersimpan");
        path
    }

    #[test]
    fn compares_coverage_of_the_two_most_recent_periods() {
        let dir = tempfile::tempdir().expect("direktori sementara dibuat");
        let before_path = coverage_image(dir.path(), "before.png", 1);
        let after_path = coverage_image(dir.path(), "after.png", 3);

        let observations = vec![
            ImageObservation::new(Uuid::new_v4(), before_path.display().to_string(), at(10, 7)),
            ImageObservation::new(Uuid::new_v4(), after_path.display().to_string(), at(20, 7)),
        ];

        let report = analyze_vegetation_change(&observations).expect("dua periode valid");

        assert_eq!(report.interval_days, 10);
        assert_eq!(report.before_coverage.coverage_percent, 25.0);
        assert_eq!(report.after_coverage.coverage_percent, 75.0);
        assert_eq!(report.change.change, 50.0);
        assert_eq!(
            report.change.to_contract_json(),
            serde_json::json!({ "before": 25.0, "after": 75.0, "delta": 50.0 })
        );
    }

    #[test]
    fn reports_a_single_period_with_a_stable_error_code() {
        let dir = tempfile::tempdir().expect("direktori sementara dibuat");
        let path = coverage_image(dir.path(), "only.png", 2);
        let observations = vec![ImageObservation::new(
            Uuid::new_v4(),
            path.display().to_string(),
            at(10, 7),
        )];

        let error = analyze_vegetation_change(&observations).expect_err("butuh dua periode");

        assert_eq!(error.code(), "TEMPORAL_ANALYSIS_ERROR");
    }

    #[test]
    fn reports_a_missing_image_file_with_a_stable_error_code() {
        let observations = vec![
            ImageObservation::new(Uuid::new_v4(), "C:/tidak/ada/before.png", at(10, 7)),
            ImageObservation::new(Uuid::new_v4(), "C:/tidak/ada/after.png", at(20, 7)),
        ];

        let error = analyze_vegetation_change(&observations).expect_err("berkas tidak ada");

        assert_eq!(error.code(), "VEGETATION_COVERAGE_ERROR");
    }

    #[test]
    fn summarizes_periods_and_skips_undated_images() {
        let summary = summarize_observations(Uuid::nil(), &[]);

        assert_eq!(summary.session_id, Uuid::nil());
        assert!(summary.periods.is_empty());
        assert!(summary.skipped.is_empty());
    }

    fn classes(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(location_id, class)| (location_id.to_string(), class.to_string()))
            .collect()
    }

    fn values(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
        entries
            .iter()
            .map(|(location_id, value)| (location_id.to_string(), *value))
            .collect()
    }

    #[test]
    fn land_cover_command_returns_sorted_changes() {
        let results = get_land_cover_changes(
            classes(&[("area-B", "water"), ("area-A", "vegetation")]),
            classes(&[("area-B", "water"), ("area-A", "built_up")]),
        )
        .expect("lokasi sama");

        let ids: Vec<&str> = results
            .iter()
            .map(|change| change.location_id.as_str())
            .collect();
        assert_eq!(ids, vec!["area-A", "area-B"]);
        assert!(results[0].changed);
        assert!(!results[1].changed);
    }

    #[test]
    fn land_cover_command_reports_mismatched_locations() {
        let error = get_land_cover_changes(
            classes(&[("area-A", "vegetation")]),
            classes(&[("area-B", "water")]),
        )
        .expect_err("lokasi berbeda");

        assert_eq!(error.code, "TEMPORAL_ANALYSIS_ERROR");
        assert!(error.message.contains("area-A"));
    }

    #[test]
    fn tree_count_command_reports_direction() {
        let before = [("area-A".to_string(), 120u32)].into_iter().collect();
        let after = [("area-A".to_string(), 105u32)].into_iter().collect();

        let results = get_tree_count_changes(before, after).expect("lokasi sama");

        assert_eq!(results[0].change, -15);
        assert_eq!(results[0].direction, TreeCountDirection::Decreased);
    }

    #[test]
    fn magnitude_commands_share_the_same_pipeline() {
        let before = values(&[("area-A", 60.0), ("area-B", 50.0)]);
        let after = values(&[("area-A", 72.0), ("area-B", 52.0)]);

        let magnitudes = get_change_magnitudes(before.clone(), after.clone()).expect("lokasi sama");

        assert_eq!(magnitudes[0].level, MagnitudeLevel::Medium);
        assert_eq!(magnitudes[1].level, MagnitudeLevel::Low);
    }

    #[test]
    fn significance_command_uses_default_threshold() {
        let before = values(&[("area-A", 60.0), ("area-B", 50.0)]);
        let after = values(&[("area-A", 72.0), ("area-B", 52.0)]);

        let results =
            get_significant_change_areas(before.clone(), after.clone(), None).expect("lokasi sama");
        let significant = results.iter().filter(|area| area.significant).count();
        assert_eq!(significant, 1);

        let stricter =
            get_significant_change_areas(before, after, Some(15.0)).expect("lokasi sama");
        assert!(stricter.iter().all(|area| !area.significant));
    }

    #[test]
    fn significance_command_rejects_negative_threshold() {
        let error = get_significant_change_areas(values(&[]), values(&[]), Some(-5.0))
            .expect_err("threshold negatif");

        assert_eq!(error.code, "TEMPORAL_ANALYSIS_ERROR");
        assert!(error.message.contains("threshold"));
    }
}
