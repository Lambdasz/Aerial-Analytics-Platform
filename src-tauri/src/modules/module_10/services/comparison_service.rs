#![allow(dead_code)]

//! Main temporal comparison orchestration service (M10.1–M10.8).

use std::collections::BTreeMap;
use std::path::Path;

use uuid::Uuid;

use crate::models::Image;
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
    ComparisonRecord, NewComparison, SessionComparison, SessionObservationPeriods,
    TimelineStepSummary, VegetationChangeReport,
};
use crate::modules::module_10::repositories::{
    get_comparison, get_comparison_detail, insert_comparison, list_active_project_sessions,
    list_comparisons, load_image_plugin_runs, load_project_plot_context, load_session_with_images,
    load_verified_session_pair, magnitude_level_name, upsert_comparison_detail,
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

pub fn get_observation_periods_impl(
    state: &AppState,
    session_id: Uuid,
) -> Result<SessionObservationPeriods, CommandError> {
    let (_, images) = {
        let conn = state.db.lock().map_err(lock_err)?;
        load_session_with_images(&conn, session_id)?
    };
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

pub fn get_vegetation_change_impl(
    state: &AppState,
    session_id: Uuid,
) -> Result<VegetationChangeReport, CommandError> {
    let (_, images) = {
        let conn = state.db.lock().map_err(lock_err)?;
        load_session_with_images(&conn, session_id)?
    };
    let observations = observations_from_images(&images).observations;
    analyze_vegetation_change(&observations).map_err(VegetationAnalysisError::into_command_error)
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
    before_session_id: Uuid,
    after_session_id: Uuid,
    threshold: Option<f64>,
) -> Result<SessionComparison, CommandError> {
    let threshold_val = threshold.unwrap_or(DEFAULT_SIGNIFICANCE_THRESHOLD);

    let (project_id, before_images, after_images) = {
        let conn = state.db.lock().map_err(lock_err)?;
        load_verified_session_pair(&conn, before_session_id, after_session_id)?
    };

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
    let (mut shared_veg_before, mut shared_veg_after, unmatched_veg) =
        intersect_location_maps(&before_veg, &after_veg);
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

/// Multi-period sequential comparison across all active dated sessions of a project.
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
        list_active_project_sessions(&conn, project_id)?
            .into_iter()
            .filter_map(|(sess_id, sess_name, images)| {
                let obs = observations_from_images(&images)
                    .observations
                    .into_iter()
                    .max_by(|a, b| a.captured_at.cmp(&b.captured_at))?;
                Some((sess_id, sess_name, obs))
            })
            .collect()
    };

    let mut ordered = session_observations;
    ordered.sort_by_key(|a| (a.2.captured_at, a.0));

    if ordered.len() < 2 {
        return Ok(Vec::new());
    }

    consecutive_windows(&ordered)
        .filter_map(|(earlier, later)| {
            if later.2.captured_at <= earlier.2.captured_at {
                return None;
            }
            Some((earlier, later))
        })
        .map(|((b_id, b_name, b_obs), (a_id, a_name, a_obs))| {
            let pair =
                compare_before_after(b_obs.clone(), a_obs.clone()).map_err(CommandError::from)?;
            let (b_cov, b_src) = coverage_for_observation(state, &pair.before)?;
            let (a_cov, a_src) = coverage_for_observation(state, &pair.after)?;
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

pub fn get_change_summary_impl(
    state: &AppState,
    project_id: Uuid,
) -> Result<Vec<ComparisonRecord>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    list_comparisons(&conn, Some(&project_id.to_string()), 50).map_err(storage_err)
}

/// Builds the canonical M10.7 -> M3.4 [`SpatialResultPayload`]. Pure.
pub fn build_spatial_contract_payload(
    report: &crate::modules::module_10::analysis::SpatialChangeReport,
) -> SpatialResultPayload {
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
    map_store: Option<&crate::modules::module_03::MapStore>,
    before_session_id: Uuid,
    after_session_id: Uuid,
    min_area_m2: Option<f64>,
) -> Result<crate::modules::module_10::analysis::SpatialChangeReport, CommandError> {
    use crate::modules::module_03::sp_result::types::{
        FieldDef, LayerDisplayMode, LayerPayload, SpatialGeometry, SpatialProperties, SpatialResult,
    };
    use crate::modules::module_10::analysis::bounds_for_observation;
    use tauri::Emitter;

    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;

    let (project_id, before_images, after_images) = {
        let conn = state.db.lock().map_err(lock_err)?;
        load_verified_session_pair(&conn, before_session_id, after_session_id)?
    };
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
        "Temporal Change {} -> {}",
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
            project_id: Some(project_id),
            session_id: None,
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
        if let Some(store) = map_store {
            if let Ok(saved) = store.with_db(|conn| {
                crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(
                    conn, &payload,
                )
                .map(|()| payload)
            }) {
                if let Some(handle) = app {
                    let _ = handle.emit("spatial_result:saved", &saved);
                }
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
