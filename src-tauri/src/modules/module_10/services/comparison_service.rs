#![allow(dead_code)]

//! Main temporal comparison orchestration service (M10.1–M10.8).

use std::collections::BTreeMap;
use std::path::Path;

use uuid::Uuid;

use crate::models::Image;
use crate::modules::module_01::SessionStore;
use crate::modules::module_10::analysis::{
    assess_spatial_comparability, build_change_visualization, build_report,
    calculate_vegetation_change, classify_change_magnitude, compare_before_after,
    consecutive_windows, describe_analytical_results, detect_significant_change_areas,
    group_by_acquisition_date, identify_land_cover_changes, latest_before_after,
    observations_from_images, summarize_land_cover_transitions, summarize_magnitudes,
    ChangeMagnitudeEntry, ImageObservation, SkippedImage, TreeCountSummary,
    VegetationCoverageChange, DEFAULT_SIGNIFICANCE_THRESHOLD,
};
use crate::modules::module_10::errors::{
    lock_err, storage_err, SpatialChangeError, TemporalChangeError, VegetationAnalysisError,
};
use crate::modules::module_10::functions::{
    get_change_area_result, get_temporal_change_result, SpatialResultItem, SpatialResultPayload,
};
use crate::modules::module_10::models::change_result::{Module11TemporalPayload, TypedMetricDelta};
use crate::modules::module_10::models::comparison::{
    ComparisonRecord, MultiPeriodReport, MultiPeriodSnapshot, NewComparison, SessionComparison,
    SessionObservationPeriods, TimelineStepSummary, VegetationChangeReport,
};
use crate::modules::module_10::repositories::{
    get_comparison, get_comparison_detail, insert_comparison, list_active_project_sessions,
    list_comparisons, list_selected_project_sessions, load_image_plugin_runs,
    load_project_plot_context, load_session_with_images, load_verified_session_pair,
    magnitude_level_name, upsert_comparison_detail,
};
use crate::modules::module_10::services::land_cover_service::extract_session_land_cover_map;
use crate::modules::module_10::services::tree_count_service::{
    evaluate_session_pair_trees, TreeEvaluationOutcome, TREE_DETECTION_PLUGIN_ID,
};
use crate::modules::module_10::services::vegetation_service::{
    coverage_for_observation, extract_session_vegetation_map, load_zonation_from_artifacts,
    mask_for_observation,
};
use crate::plugin_manager::error::CommandError;
use crate::AppState;

const MAX_COMPARABLE_SITE_DISTANCE_M: f64 = 5_000.0;

/// Retains only shared keys between `before` and `after` maps, collecting unmatched labels. Pure.
pub fn intersect_location_maps<T: Clone>(
    before: &BTreeMap<String, T>,
    after: &BTreeMap<String, T>,
) -> (BTreeMap<String, T>, BTreeMap<String, T>, Vec<String>) {
    let shared_before: BTreeMap<String, T> = before
        .iter()
        .filter(|(k, _)| after.contains_key(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let shared_after: BTreeMap<String, T> = after
        .iter()
        .filter(|(k, _)| before.contains_key(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let unmatched: Vec<String> = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .chain(after.keys().filter(|k| !before.contains_key(*k)))
        .cloned()
        .collect();

    (shared_before, shared_after, unmatched)
}

/// Pure part of `get_observation_periods`.
pub fn summarize_observations(session_id: Uuid, images: &[Image]) -> SessionObservationPeriods {
    let collection = observations_from_images(images);
    SessionObservationPeriods {
        session_id,
        periods: group_by_acquisition_date(&collection.observations),
        skipped: collection.skipped,
    }
}

/// Groups a session's images by capture date.
pub fn get_observation_periods_impl(
    store: &SessionStore,
    session_id: Uuid,
) -> Result<SessionObservationPeriods, CommandError> {
    let (_, images) = load_session_with_images(store, session_id)?;
    Ok(summarize_observations(session_id, &images))
}

/// Pure intra-session vegetation analysis across the latest two capture dates.
pub fn analyze_vegetation_change(
    observations: &[ImageObservation],
) -> Result<VegetationChangeReport, VegetationAnalysisError> {
    let comparison = latest_before_after(observations)?;
    let spatial_comparability = assess_spatial_comparability(
        &comparison.before,
        &comparison.after,
        MAX_COMPARABLE_SITE_DISTANCE_M,
    );

    let before_coverage = crate::modules::module_10::analysis::coverage_from_image_path(
        Path::new(&comparison.before.file_path),
    )?;
    let after_coverage = crate::modules::module_10::analysis::coverage_from_image_path(Path::new(
        &comparison.after.file_path,
    ))?;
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

/// Measures the vegetation coverage change between the first and last date of one session.
pub fn get_vegetation_change_impl(
    state: &AppState,
    store: &SessionStore,
    session_id: Uuid,
) -> Result<VegetationChangeReport, CommandError> {
    let (_, images) = load_session_with_images(store, session_id)?;
    let observations = observations_from_images(&images).observations;
    let comparison = latest_before_after(&observations)
        .map_err(|e| VegetationAnalysisError::from(e).into_command_error())?;
    let spatial_comparability = assess_spatial_comparability(
        &comparison.before,
        &comparison.after,
        MAX_COMPARABLE_SITE_DISTANCE_M,
    );
    let (before_coverage, _) = coverage_for_observation(state, &comparison.before)?;
    let (after_coverage, _) = coverage_for_observation(state, &comparison.after)?;
    let change = calculate_vegetation_change(
        before_coverage.coverage_percent,
        after_coverage.coverage_percent,
    )
    .map_err(|e| VegetationAnalysisError::from(e).into_command_error())?;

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

fn select_latest_observation(
    images: &[Image],
    label: &str,
) -> Result<(ImageObservation, Vec<SkippedImage>), CommandError> {
    let collection = observations_from_images(images);
    let latest = collection
        .observations
        .into_iter()
        .max_by(|left, right| left.captured_at.cmp(&right.captured_at))
        .ok_or_else(|| CommandError {
            code: "TEMPORAL_NO_DATED_IMAGES".to_string(),
            message: format!(
                "The {label} session contains no analysis-ready images with an EXIF capture timestamp."
            ),
        })?;
    Ok((latest, collection.skipped))
}

/// Runs a full Before/After comparison between two sessions (M10.1–M10.8).
pub fn compare_sessions_impl(
    state: &AppState,
    store: &SessionStore,
    before_session_id: Uuid,
    after_session_id: Uuid,
    threshold: Option<f64>,
) -> Result<SessionComparison, CommandError> {
    let threshold_val = threshold.unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD);

    let (project_id, before_images, after_images) =
        load_verified_session_pair(store, before_session_id, after_session_id)?;

    let (before_obs, before_skipped) = select_latest_observation(&before_images, "baseline")?;
    let (after_obs, after_skipped) = select_latest_observation(&after_images, "target")?;
    let skipped_images: Vec<SkippedImage> =
        before_skipped.into_iter().chain(after_skipped).collect();

    let comparison = compare_before_after(before_obs, after_obs).map_err(CommandError::from)?;
    let spatial_comparability = assess_spatial_comparability(
        &comparison.before,
        &comparison.after,
        MAX_COMPARABLE_SITE_DISTANCE_M,
    );

    let (before_coverage, before_coverage_source) =
        coverage_for_observation(state, &comparison.before)?;
    let (after_coverage, after_coverage_source) =
        coverage_for_observation(state, &comparison.after)?;
    let change = calculate_vegetation_change(
        before_coverage.coverage_percent,
        after_coverage.coverage_percent,
    )
    .map_err(CommandError::from)?;
    let magnitude = (change.change.abs() * 100.0).round() / 100.0;
    let level = classify_change_magnitude(magnitude).map_err(CommandError::from)?;

    // Read plugin runs STRICTLY for the chosen representative Before and After image IDs.
    let (before_runs, after_runs, plots, indicators) = {
        let conn = state.db.lock().map_err(lock_err)?;
        let before_runs = load_image_plugin_runs(&conn, comparison.before.image_id)?;
        let after_runs = load_image_plugin_runs(&conn, comparison.after.image_id)?;
        let (plots, indicators) = load_project_plot_context(&conn, &project_id);
        (before_runs, after_runs, plots, indicators)
    };

    // Strict Module 7 (tree-detection-counting) comparison tied to exact Before & After images.
    let before_id_str = comparison.before.image_id.to_string();
    let after_id_str = comparison.after.image_id.to_string();
    let location_label = if plots.len() == 1 {
        plots[0].name.as_str()
    } else {
        "Session Area"
    };

    let tree_outcome = evaluate_session_pair_trees(
        location_label,
        &before_id_str,
        &before_runs,
        &after_id_str,
        &after_runs,
    );
    let (
        tree_count_available,
        tree_count_unavailable_reason,
        tree_count_changes,
        tree_count_summary,
        tree_density_comparison,
        tree_metric_delta,
    ) = match tree_outcome {
        TreeEvaluationOutcome::Available(bundle) => (
            true,
            None,
            bundle.changes,
            bundle.summary,
            bundle.density,
            Some(bundle.metric_delta),
        ),
        TreeEvaluationOutcome::Unavailable { reason } => (
            false,
            Some(reason),
            Vec::new(),
            TreeCountSummary::default(),
            None,
            None,
        ),
    };

    // M10.4 Land-Cover Change.
    let before_lc = extract_session_land_cover_map(
        &before_session_id.to_string(),
        &before_runs,
        &plots,
        &indicators,
    );
    let after_lc = extract_session_land_cover_map(
        &after_session_id.to_string(),
        &after_runs,
        &plots,
        &indicators,
    );
    let (shared_lc_before, shared_lc_after, unmatched_lc) =
        intersect_location_maps(&before_lc, &after_lc);
    let land_cover_available = !shared_lc_before.is_empty();
    let land_cover_changes = if land_cover_available {
        identify_land_cover_changes(&shared_lc_before, &shared_lc_after)
            .map_err(CommandError::from)?
    } else {
        Vec::new()
    };
    let land_cover_summary = summarize_land_cover_transitions(&land_cover_changes);

    // M10.6 & M10.7 Vegetation coverage per zone / plot.
    let before_veg = extract_session_vegetation_map(
        &before_session_id.to_string(),
        &before_runs,
        &plots,
        &indicators,
        load_zonation_from_artifacts(&before_runs),
    );
    let after_veg = extract_session_vegetation_map(
        &after_session_id.to_string(),
        &after_runs,
        &plots,
        &indicators,
        load_zonation_from_artifacts(&after_runs),
    );
    let (raw_veg_before, raw_veg_after, unmatched_veg) =
        intersect_location_maps(&before_veg, &after_veg);
    let (shared_veg_before, shared_veg_after) = if raw_veg_before.is_empty() {
        (
            BTreeMap::from([("Session Footprint".to_string(), change.before)]),
            BTreeMap::from([("Session Footprint".to_string(), change.after)]),
        )
    } else {
        (raw_veg_before, raw_veg_after)
    };
    let location_magnitudes =
        detect_significant_change_areas(&shared_veg_before, &shared_veg_after, threshold_val)
            .map_err(CommandError::from)?;
    let raw_magnitudes: Vec<ChangeMagnitudeEntry> = location_magnitudes
        .iter()
        .map(|entry| entry.change.clone())
        .collect();
    let magnitude_summary = summarize_magnitudes(&raw_magnitudes);

    let contributing_plugins: Vec<String> = before_runs
        .iter()
        .chain(after_runs.iter())
        .filter(|r| r.plugin_id != TREE_DETECTION_PLUGIN_ID || tree_count_available)
        .map(|r| r.plugin_id.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let unmatched_locations: Vec<String> = unmatched_lc
        .into_iter()
        .chain(unmatched_veg)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let visualization = build_change_visualization(
        comparison.before.file_path.clone(),
        comparison.after.file_path.clone(),
        land_cover_changes.clone(),
        tree_count_changes.clone(),
        Some(change),
    );
    let transition_json = serde_json::to_value(&land_cover_summary.transitions)
        .unwrap_or_else(|_| serde_json::json!({}));
    let tree_delta_i32 = if tree_count_available {
        i32::try_from(tree_count_summary.net_change).unwrap_or(0)
    } else {
        0
    };
    let temporal_change_result =
        get_temporal_change_result(change.to_contract_json(), transition_json, tree_delta_i32);

    let veg_direction = if change.change > 0.0 {
        "meningkat"
    } else if change.change < 0.0 {
        "menurun"
    } else {
        "tetap"
    };
    let module11_payload = Module11TemporalPayload {
        integration_status: "pending_external_confirmation".to_string(),
        vegetation_coverage: TypedMetricDelta {
            metric: "vegetation_coverage_percent".to_string(),
            unit: "percentage_points".to_string(),
            before: change.before,
            after: change.after,
            delta: change.change,
            direction: veg_direction.to_string(),
        },
        tree_count: tree_metric_delta,
        tree_density: tree_density_comparison.clone(),
        land_cover_transitions: land_cover_summary.transitions.clone(),
    };

    let summary =
        describe_analytical_results(&land_cover_changes, &tree_count_changes, Some(change));

    // Store vegetation_coverage_percent ONLY into temporal_comparison so Module 11 UI
    // (which hardcodes `pp`) never renders mixed-unit rows or distorted chart scales.
    let stored = {
        let conn = state.db.lock().map_err(lock_err)?;
        let record = insert_comparison(
            &conn,
            &NewComparison {
                project_id: Some(project_id),
                before_session_id: before_session_id.to_string(),
                after_session_id: after_session_id.to_string(),
                before_image_id: before_id_str,
                after_image_id: after_id_str,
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
        .map_err(storage_err)?;
        upsert_comparison_detail(&conn, &record.id, &module11_payload).map_err(storage_err)?;
        record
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
        tree_count_unavailable_reason,
        tree_count_changes,
        tree_count_summary,
        tree_density_comparison,
        location_magnitudes,
        magnitude_summary,
        unmatched_locations,
        skipped_images,
        visualization,
        temporal_change_result,
        module11_payload,
        summary,
    })
}

fn parse_significance_threshold(threshold: Option<f64>) -> Result<f64, CommandError> {
    threshold
        .map(|t| {
            if !t.is_finite() || t < 0.0 {
                Err(TemporalChangeError::NegativeThreshold { value: t })
            } else {
                Ok(t)
            }
        })
        .transpose()
        .map_err(CommandError::from)
        .map(|opt| opt.unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD))
}

fn sort_session_observations(
    items: Vec<(Uuid, String, ImageObservation)>,
) -> Vec<(Uuid, String, ImageObservation)> {
    items
        .into_iter()
        .map(|item| ((item.2.captured_at, item.0), item))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect()
}

fn build_timeline_step(
    state: &AppState,
    earlier: &(Uuid, String, ImageObservation),
    later: &(Uuid, String, ImageObservation),
    threshold_val: f64,
) -> Result<TimelineStepSummary, CommandError> {
    let (b_id, b_name, b_obs) = earlier;
    let (a_id, a_name, a_obs) = later;
    let pair = compare_before_after(b_obs.clone(), a_obs.clone()).map_err(CommandError::from)?;
    let (b_cov, b_src) = coverage_for_observation(state, &pair.before)?;
    let (a_cov, a_src) = coverage_for_observation(state, &pair.after)?;
    let veg_change = calculate_vegetation_change(b_cov.coverage_percent, a_cov.coverage_percent)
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
}

/// Multi-period sequential comparison across all active dated sessions of a project.
pub fn compare_project_timeline_impl(
    state: &AppState,
    store: &SessionStore,
    project_id: Uuid,
    threshold: Option<f64>,
) -> Result<Vec<TimelineStepSummary>, CommandError> {
    let threshold_val = parse_significance_threshold(threshold)?;

    let session_observations: Vec<(Uuid, String, ImageObservation)> =
        list_active_project_sessions(store, project_id)?
            .into_iter()
            .filter_map(|(sess_id, sess_name, images)| {
                let obs = observations_from_images(&images)
                    .observations
                    .into_iter()
                    .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
                Some((sess_id, sess_name, obs))
            })
            .collect();

    let ordered = sort_session_observations(session_observations);
    if ordered.len() < 2 {
        return Ok(Vec::new());
    }

    consecutive_windows(&ordered)
        .filter(|(earlier, later)| later.2.captured_at > earlier.2.captured_at)
        .map(|(earlier, later)| build_timeline_step(state, earlier, later, threshold_val))
        .collect()
}

/// Chronological comparison across 2 or more user-selected periods/sessions (e.g. 3, 5, 7 periods).
pub fn compare_selected_periods_impl(
    state: &AppState,
    store: &SessionStore,
    project_id: Uuid,
    session_ids: &[Uuid],
    threshold: Option<f64>,
) -> Result<MultiPeriodReport, CommandError> {
    let threshold_val = parse_significance_threshold(threshold)?;
    let raw_sessions = if session_ids.is_empty() {
        list_active_project_sessions(store, project_id)?
    } else {
        list_selected_project_sessions(store, project_id, session_ids)?
    };
    let session_observations: Vec<(Uuid, String, ImageObservation)> = raw_sessions
        .into_iter()
        .filter_map(|(sess_id, sess_name, images)| {
            let obs = observations_from_images(&images)
                .observations
                .into_iter()
                .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
            Some((sess_id, sess_name, obs))
        })
        .collect();

    let ordered = sort_session_observations(session_observations);
    if ordered.len() < 2 {
        return Err(TemporalChangeError::InsufficientPeriods {
            found: ordered.len(),
        }
        .into());
    }

    let periods: Vec<MultiPeriodSnapshot> = ordered
        .iter()
        .map(|(sess_id, sess_name, obs)| {
            let (cov, src) = coverage_for_observation(state, obs)?;
            Ok(MultiPeriodSnapshot {
                session_id: sess_id.to_string(),
                session_name: sess_name.clone(),
                date: obs.acquisition_date().to_string(),
                observation: obs.clone(),
                coverage_percent: cov.coverage_percent,
                coverage_source: src,
            })
        })
        .collect::<Result<Vec<_>, CommandError>>()?;

    let steps: Vec<TimelineStepSummary> = consecutive_windows(&ordered)
        .filter(|(earlier, later)| later.2.captured_at > earlier.2.captured_at)
        .map(|(earlier, later)| build_timeline_step(state, earlier, later, threshold_val))
        .collect::<Result<Vec<_>, CommandError>>()?;

    let first = &periods[0];
    let last = &periods[periods.len() - 1];
    let total_interval_days =
        (last.observation.acquisition_date() - first.observation.acquisition_date()).num_days();
    let net_change_percent =
        ((last.coverage_percent - first.coverage_percent) * 100.0).round() / 100.0;

    Ok(MultiPeriodReport {
        project_id: project_id.to_string(),
        periods,
        steps,
        total_interval_days,
        net_change_percent,
        significance_threshold: threshold_val,
    })
}

/// Writes a stored comparison to a JSON (or CSV) export file and returns its path.
pub fn export_comparison_json_impl(
    state: &AppState,
    comparison_id: String,
) -> Result<String, CommandError> {
    let (record, detail) = {
        let conn = state.db.lock().map_err(lock_err)?;
        let record = get_comparison(&conn, &comparison_id)
            .map_err(storage_err)?
            .ok_or_else(|| CommandError {
                code: "TEMPORAL_COMPARISON_NOT_FOUND".to_string(),
                message: format!("comparison '{comparison_id}' not found"),
            })?;
        let detail = get_comparison_detail(&conn, &comparison_id).map_err(storage_err)?;
        (record, detail)
    };

    let change = VegetationCoverageChange {
        before: record.before_value,
        after: record.after_value,
        change: record.delta,
    };
    let summary = describe_analytical_results(&[], &[], Some(change));
    let tree_count_delta_value = detail
        .as_ref()
        .and_then(|d| d.tree_count.as_ref().map(|t| t.delta as i64));
    let temporal_contract = get_temporal_change_result(
        change.to_contract_json(),
        detail
            .as_ref()
            .and_then(|d| serde_json::to_value(&d.land_cover_transitions).ok())
            .unwrap_or_else(|| serde_json::json!({})),
        tree_count_delta_value
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0),
    );
    let payload = serde_json::json!({
        "comparison_id": record.id,
        "metric": record.metric,
        "unit": "percentage_points",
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
        "tree_count": detail.as_ref().and_then(|d| d.tree_count.clone()),
        "tree_density": detail.as_ref().and_then(|d| d.tree_density.clone()),
        "module11_payload": detail,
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

fn load_comparison_with_detail(
    state: &AppState,
    comparison_id: &str,
) -> Result<
    (
        ComparisonRecord,
        Option<crate::modules::module_10::models::change_result::Module11TemporalPayload>,
    ),
    CommandError,
> {
    let conn = state.db.lock().map_err(lock_err)?;
    let record = get_comparison(&conn, comparison_id)
        .map_err(storage_err)?
        .ok_or_else(|| CommandError {
            code: "TEMPORAL_COMPARISON_NOT_FOUND".to_string(),
            message: format!("comparison '{comparison_id}' not found"),
        })?;
    let detail = get_comparison_detail(&conn, comparison_id).map_err(storage_err)?;
    Ok((record, detail))
}

fn write_export_file(filename: &str, content: &str) -> Result<String, CommandError> {
    let exports = crate::modules::module_03::state::get_global_state()
        .storage_dir
        .join("exports");
    std::fs::create_dir_all(&exports).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("cannot create '{}': {error}", exports.display()),
    })?;
    let path = exports.join(filename);
    std::fs::write(&path, content).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("cannot write '{}': {error}", path.display()),
    })?;
    Ok(path.to_string_lossy().into_owned())
}

/// Exports a formal, printable HTML report (Save-as-PDF ready) for one stored comparison (Module 10.8).
pub fn export_comparison_report_html_impl(
    state: &AppState,
    comparison_id: String,
) -> Result<String, CommandError> {
    let (record, detail) = load_comparison_with_detail(state, &comparison_id)?;
    let tree_section = detail
        .as_ref()
        .and_then(|d| d.tree_count.as_ref())
        .map(|tc| {
            format!(
                "<tr><td>Tree Crown Count</td><td>{:.0} pohon</td><td>{:.0} pohon</td><td>{:+.0} pohon ({})</td></tr>",
                tc.before, tc.after, tc.delta, tc.direction
            )
        })
        .unwrap_or_else(|| {
            "<tr><td>Tree Crown Count</td><td colspan=\"3\">Tidak tersedia (Module 7 belum dijalankan dengan model valid)</td></tr>"
                .to_string()
        });
    let density_section = detail
        .as_ref()
        .and_then(|d| d.tree_density.as_ref())
        .map(|td| {
            format!(
                "<tr><td>Tree Density ({})</td><td>{:.2}</td><td>{:.2}</td><td>{:+.2}</td></tr>",
                td.unit, td.before_density, td.after_density, td.density_delta
            )
        })
        .unwrap_or_default();
    let transitions_rows = detail
        .as_ref()
        .map(|d| {
            if d.land_cover_transitions.is_empty() {
                "<tr><td colspan=\"2\">Tidak ada perubahan kelas tutupan lahan tercatat</td></tr>"
                    .to_string()
            } else {
                d.land_cover_transitions
                    .iter()
                    .map(|(k, v)| format!("<tr><td>{k}</td><td>{v} zona</td></tr>"))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        })
        .unwrap_or_else(|| {
            "<tr><td colspan=\"2\">Tidak ada data transisi tutupan lahan</td></tr>".to_string()
        });

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="UTF-8" />
  <title>Laporan Analisis Perubahan Temporal — {id}</title>
  <style>
    body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; color: #0f172a; max-width: 900px; margin: 32px auto; padding: 0 24px; line-height: 1.55; }}
    h1 {{ font-size: 22px; margin-bottom: 4px; }}
    .meta {{ color: #475569; font-size: 13px; margin-bottom: 24px; border-bottom: 2px solid #e2e8f0; padding-bottom: 12px; }}
    h2 {{ font-size: 16px; margin-top: 24px; color: #1e293b; border-left: 4px solid #1d4ed8; padding-left: 10px; }}
    table {{ width: 100%; border-collapse: collapse; margin-top: 10px; font-size: 13.5px; }}
    th, td {{ border: 1px solid #cbd5e1; padding: 8px 10px; text-align: left; }}
    th {{ background: #f1f5f9; font-weight: 600; }}
    .refs {{ background: #f8fafc; border: 1px solid #e2e8f0; padding: 14px; border-radius: 8px; font-size: 12.5px; margin-top: 16px; }}
    @media print {{ body {{ margin: 0; }} }}
  </style>
</head>
<body>
  <h1>Laporan Analisis Perubahan Temporal (Module 10)</h1>
  <div class="meta">
    <strong>ID Perbandingan (SQLite <code>temporal_comparison</code>):</strong> {id}<br/>
    <strong>Periode:</strong> {before_date} &rarr; {after_date} ({interval_days} hari)<br/>
    <strong>Dibuat Pada:</strong> {created_at}
  </div>

  <h2>1. Ringkasan Metrik Perubahan</h2>
  <table>
    <thead>
      <tr><th>Metrik</th><th>Before ({before_date})</th><th>After ({after_date})</th><th>Perubahan (Delta)</th></tr>
    </thead>
    <tbody>
      <tr>
        <td>Tutupan Vegetasi (%)</td>
        <td>{before_val:.2}%</td>
        <td>{after_val:.2}%</td>
        <td><strong>{delta:+.2}%</strong> (Magnitude: {magnitude:.2}% &mdash; Tingkat: {level})</td>
      </tr>
      {tree_section}
      {density_section}
    </tbody>
  </table>

  <h2>2. Matriks Transisi Tutupan Lahan (Module 10.4)</h2>
  <table>
    <thead><tr><th>Transisi Kelas</th><th>Jumlah Zona</th></tr></thead>
    <tbody>{transitions_rows}</tbody>
  </table>

  <h2>3. Referensi Ilmiah Ambang Batas (Threshold)</h2>
  <div class="refs">
    <ul>
      <li><strong>Low (&lt; 5%):</strong> Dalam rentang variabilitas alami / noise pencahayaan segmentasi vegetasi RGB berbasis indeks ExG (<em>Woebbecke et al., 1995, Trans. ASAE 38(1):259–269; Meyer &amp; Neto, 2008, Comput. Electron. Agric. 63(2):282–293</em>).</li>
      <li><strong>Medium (5% – &lt; 15%, ambang signifikansi default 10%):</strong> Selaras dengan kriteria ambang tutupan tajuk 10% pada <em>FAO Global Forest Resources Assessment (FAO FRA 2020)</em> untuk perubahan tutupan vegetasi yang signifikan secara operasional.</li>
      <li><strong>High (&ge; 15%):</strong> Perubahan tutupan lahan / gangguan kanopi intensif pada analisis deteksi perubahan multi-temporal (<em>Lu et al., 2004, Int. J. Remote Sens. 25(12):2365–2407</em>).</li>
    </ul>
  </div>
</body>
</html>
"#,
        id = record.id,
        before_date = record.before_date,
        after_date = record.after_date,
        interval_days = record.interval_days,
        created_at = record.created_at,
        before_val = record.before_value,
        after_val = record.after_value,
        delta = record.delta,
        magnitude = record.magnitude,
        level = record.magnitude_level,
        tree_section = tree_section,
        density_section = density_section,
        transitions_rows = transitions_rows,
    );

    write_export_file(&format!("temporal_report_{}.html", record.id), &html)
}

/// Exports a tabular CSV report for one stored comparison (Module 10.8).
pub fn export_comparison_csv_impl(
    state: &AppState,
    comparison_id: String,
) -> Result<String, CommandError> {
    let (record, _) = load_comparison_with_detail(state, &comparison_id)?;
    let csv = format!(
        "comparison_id,project_id,before_session_id,after_session_id,before_date,after_date,interval_days,metric,before_percent,after_percent,delta_percent,magnitude_percent,magnitude_level,created_at\n{},{},{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{},{}\n",
        record.id,
        record.project_id.unwrap_or_default(),
        record.before_session_id,
        record.after_session_id,
        record.before_date,
        record.after_date,
        record.interval_days,
        record.metric,
        record.before_value,
        record.after_value,
        record.delta,
        record.magnitude,
        record.magnitude_level,
        record.created_at,
    );
    write_export_file(&format!("temporal_report_{}.csv", record.id), &csv)
}

/// Summarises every stored comparison of a project.
pub fn get_change_summary_impl(
    state: &AppState,
    project_id: Uuid,
) -> Result<Vec<ComparisonRecord>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    list_comparisons(&conn, Some(&project_id.to_string()), 50).map_err(storage_err)
}

fn bbox_polygon_geojson([min_lon, min_lat, max_lon, max_lat]: [f64; 4]) -> serde_json::Value {
    serde_json::json!({
        "type": "Polygon",
        "coordinates": [[
            [min_lon, min_lat],
            [max_lon, min_lat],
            [max_lon, max_lat],
            [min_lon, max_lat],
            [min_lon, min_lat],
        ]]
    })
}

fn feature_to_spatial_item(
    layer_id: &str,
    feature: &crate::modules::module_10::analysis::ChangeFeature,
) -> SpatialResultItem {
    SpatialResultItem {
        source: layer_id.to_string(),
        geometry: bbox_polygon_geojson(feature.bbox),
        properties: serde_json::json!({
            "change_type": feature.change_type,
            "area_m2": feature.area_m2.round(),
            "pixels": feature.pixels,
        }),
    }
}

/// Builds the canonical M10.7 -> M3.4 [`SpatialResultPayload`]. Pure.
pub fn build_spatial_contract_payload(
    report: &crate::modules::module_10::analysis::SpatialChangeReport,
) -> SpatialResultPayload {
    let items: Vec<SpatialResultItem> = report
        .features
        .iter()
        .map(|feature| feature_to_spatial_item(&report.layer_id, feature))
        .collect();

    get_change_area_result(report.layer_id.clone(), report.layer_name.clone(), items)
}

fn extract_polygon_rings(geometry: &serde_json::Value) -> Option<Vec<Vec<Vec<f64>>>> {
    let rings = geometry.get("coordinates")?.as_array()?;
    Some(
        rings
            .iter()
            .map(|ring| {
                ring.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|pt| {
                        let arr = pt.as_array()?;
                        Some(vec![arr.first()?.as_f64()?, arr.get(1)?.as_f64()?])
                    })
                    .collect()
            })
            .collect(),
    )
}

fn contract_item_to_spatial_result(
    item: SpatialResultItem,
) -> Option<crate::modules::module_03::sp_result::types::SpatialResult> {
    use crate::modules::module_03::sp_result::types::{
        SpatialGeometry, SpatialProperties, SpatialResult,
    };
    let coords = extract_polygon_rings(&item.geometry)?;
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
}

fn build_spatial_layer_fields() -> Vec<crate::modules::module_03::sp_result::types::FieldDef> {
    use crate::modules::module_03::sp_result::types::FieldDef;
    vec![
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
    ]
}

fn publish_spatial_layer_to_module3(
    app: Option<&tauri::AppHandle>,
    map_store: Option<&crate::modules::module_03::MapStore>,
    project_id: String,
    report: &crate::modules::module_10::analysis::SpatialChangeReport,
) {
    use crate::modules::module_03::sp_result::types::{LayerDisplayMode, LayerPayload};
    use tauri::Emitter;

    let features: Vec<_> = build_spatial_contract_payload(report)
        .spatial_results
        .into_iter()
        .filter_map(contract_item_to_spatial_result)
        .collect();
    if features.is_empty() {
        return;
    }

    let payload = LayerPayload {
        layer_id: report.layer_id.clone(),
        project_id: Some(project_id),
        session_id: None,
        layer_name: report.layer_name.clone(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#b42318".to_string(),
            opacity: 0.45,
            image_url: None,
            fields: Some(build_spatial_layer_fields()),
        },
        spatial_results: features,
        updated_at: Some(chrono::Utc::now().to_rfc3339()),
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };
    if let Some(store) = map_store {
        if let Ok(saved) = store.with_db(|conn| {
            crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(conn, &payload)
                .map(|()| payload)
        }) {
            if let Some(handle) = app {
                let _ = handle.emit("spatial_result:saved", &saved);
            }
        }
    }
}

fn finalize_spatial_report(
    base: crate::modules::module_10::analysis::SpatialChangeReport,
    magnitude_level: String,
    before_mask_source: String,
    after_mask_source: String,
) -> crate::modules::module_10::analysis::SpatialChangeReport {
    crate::modules::module_10::analysis::SpatialChangeReport {
        magnitude_level,
        before_mask_source,
        after_mask_source,
        ..base
    }
}

/// Detects the areas of vegetation gain and loss between two observations and publishes them as a map layer.
pub fn detect_change_areas_impl(
    app: Option<&tauri::AppHandle>,
    state: &AppState,
    store: &SessionStore,
    map_store: Option<&crate::modules::module_03::MapStore>,
    before_session_id: Uuid,
    after_session_id: Uuid,
    min_area_m2: Option<f64>,
) -> Result<crate::modules::module_10::analysis::SpatialChangeReport, CommandError> {
    use crate::modules::module_10::analysis::bounds_for_observation;

    if app.is_some() {
        crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;
    }

    let (project_id, before_images, after_images) =
        load_verified_session_pair(store, before_session_id, after_session_id)?;
    let (before_obs, _) = select_latest_observation(&before_images, "baseline")?;
    let (after_obs, _) = select_latest_observation(&after_images, "target")?;
    let comparison = compare_before_after(before_obs, after_obs).map_err(CommandError::from)?;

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

    let (before_mask, before_mask_source) =
        mask_for_observation(state, &comparison.before, before_bounds)?;
    let (after_mask, after_mask_source) =
        mask_for_observation(state, &comparison.after, after_bounds)?;

    let short = |id: Uuid| id.to_string().replace('-', "")[..8].to_string();
    let layer_id = format!(
        "temporal_{}_{}",
        short(before_session_id),
        short(after_session_id)
    );
    let layer_name = format!(
        "Temporal Change {} -> {}",
        comparison.before.acquisition_date(),
        comparison.after.acquisition_date()
    );
    let raw_report = build_report(
        &before_mask,
        &after_mask,
        min_area_m2.unwrap_or(10.0),
        "rendah".to_string(),
        layer_id,
        layer_name,
    )
    .map_err(spatial_error)?;
    let level = classify_change_magnitude(raw_report.changed_fraction_percent)
        .map_err(CommandError::from)?;
    let report = finalize_spatial_report(
        raw_report,
        magnitude_level_name(level).to_string(),
        before_mask_source,
        after_mask_source,
    );

    publish_spatial_layer_to_module3(app, map_store, project_id, &report);
    Ok(report)
}

fn spatial_error(error: SpatialChangeError) -> CommandError {
    CommandError {
        code: "TEMPORAL_SPATIAL_ERROR".to_string(),
        message: error.to_string(),
    }
}
