#![allow(dead_code)]

//! Vegetation coverage resolution (Module 5.1 / 4.x plugins with ExG fallback) and mask loading.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::modules::module_09::{indicators::IndicatorRecord, plots::PlotRecord};
use crate::modules::module_10::analysis::{
    coverage_from_image_path, mask_from_image, mask_from_png, ImageObservation, VegetationCoverage,
    VegetationMask,
};
use crate::modules::module_10::errors::{lock_err, storage_err};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store::{self, ImagePluginResult};
use crate::AppState;

/// Allowed plugin sources for vegetation coverage percentage (excludes demo plugins).
const VEGETATION_PLUGIN_IDS: [&str; 3] = [
    "vegetation-coverage-analytics",
    "rgb-vegetation-detection",
    "rgb-landcover-classification",
];

/// Parses a Module 5.1 `coverage_zonation` or `plot_coverage` GeoJSON FeatureCollection. Pure.
pub fn parse_zonation_geojson(geojson: &Value) -> BTreeMap<String, f64> {
    let Some(features) = geojson.get("features").and_then(Value::as_array) else {
        return BTreeMap::new();
    };

    features
        .iter()
        .filter_map(|feature| {
            let props = feature.get("properties")?.as_object()?;
            let id = ["plot_name", "plot_id", "cell_id", "id"]
                .iter()
                .find_map(|k| props.get(*k).and_then(Value::as_str))?
                .trim();
            if id.is_empty() {
                return None;
            }
            let pct = ["coverage_percentage", "vegetation_coverage_pct", "coverage"]
                .iter()
                .find_map(|k| props.get(*k).and_then(Value::as_f64))?;
            (pct.is_finite() && (0.0..=100.0).contains(&pct))
                .then(|| (id.to_string(), pct.clamp(0.0, 100.0)))
        })
        .collect()
}

fn read_zonation_file(path_str: &str) -> Option<BTreeMap<String, f64>> {
    let text = std::fs::read_to_string(Path::new(path_str)).ok()?;
    let json_val = serde_json::from_str::<Value>(&text).ok()?;
    let parsed = parse_zonation_geojson(&json_val);
    (!parsed.is_empty()).then_some(parsed)
}

/// Reads a zonation GeoJSON artifact referenced by Module 5.1 runs using functional iterators. I/O helper.
pub fn load_zonation_from_artifacts(runs: &[ImagePluginResult]) -> BTreeMap<String, f64> {
    runs.iter()
        .filter_map(|run| run.artifacts.as_object())
        .flat_map(|artifacts| {
            ["plot_coverage", "coverage_zonation"]
                .into_iter()
                .filter_map(move |key| {
                    artifacts
                        .get(key)
                        .and_then(|a| a.get("file_path"))
                        .and_then(Value::as_str)
                })
        })
        .find_map(read_zonation_file)
        .unwrap_or_default()
}

fn extract_plot_indicator_vegetation(
    session_plots: &BTreeMap<String, String>,
    indicators: &[IndicatorRecord],
) -> BTreeMap<String, f64> {
    indicators
        .iter()
        .filter_map(|ind| {
            let label = session_plots.get(&ind.plot_id)?;
            matches!(
                ind.indicator.as_str(),
                "coverage_percentage" | "vegetation_coverage_pct"
            )
            .then_some(())?;
            let val = ind
                .value
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))?;
            Some((label.clone(), val))
        })
        .collect()
}

fn extract_plugin_location_vegetation(runs: &[ImagePluginResult]) -> BTreeMap<String, f64> {
    runs.iter()
        .filter(|run| VEGETATION_PLUGIN_IDS.contains(&run.plugin_id.as_str()))
        .filter_map(|run| {
            run.metrics
                .get("vegetation_coverage_by_location")
                .and_then(Value::as_object)
        })
        .flat_map(|by_loc| by_loc.iter())
        .filter_map(|(loc, val)| {
            let pct = val
                .as_f64()
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))?;
            Some((loc.clone(), pct))
        })
        .collect()
}

/// Extracts per-location vegetation percentages for one session. Pure.
pub fn extract_session_vegetation_map(
    session_id: &str,
    runs: &[ImagePluginResult],
    plots: &[PlotRecord],
    indicators: &[IndicatorRecord],
    zonation_cells: BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    let session_plots: BTreeMap<String, String> = plots
        .iter()
        .filter(|plot| plot.session_id.as_deref() == Some(session_id))
        .map(|plot| (plot.id.clone(), plot.name.clone()))
        .collect();

    let plot_veg = extract_plot_indicator_vegetation(&session_plots, indicators);
    if !plot_veg.is_empty() {
        return plot_veg;
    }
    if !zonation_cells.is_empty() {
        return zonation_cells;
    }
    extract_plugin_location_vegetation(runs)
}

/// Resolves whole-image vegetation coverage from stored plugin output on `observation.image_id`
/// or falls back to direct Excess Green (ExG) measurement.
pub fn coverage_for_observation(
    state: &AppState,
    observation: &ImageObservation,
) -> Result<(VegetationCoverage, String), CommandError> {
    let runs = {
        let conn = state.db.lock().map_err(lock_err)?;
        result_store::latest_for_image(&conn, &observation.image_id.to_string())
            .map_err(storage_err)?
    };

    let stored = VEGETATION_PLUGIN_IDS.iter().find_map(|pid| {
        let run = runs.iter().find(|r| r.plugin_id == *pid)?;
        if let Some(pct) = [
            "coverage_percentage",
            "vegetation_coverage_pct",
            "vegetation_pct",
        ]
        .iter()
        .find_map(|key| run.metrics.get(*key).and_then(Value::as_f64))
        .filter(|v| v.is_finite())
        {
            let total_px = run
                .metrics
                .get("total_pixels")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let veg_px = run
                .metrics
                .get("vegetation_pixels")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return Some((
                VegetationCoverage {
                    sampled_pixels: total_px,
                    vegetation_pixels: veg_px,
                    coverage_percent: pct.clamp(0.0, 100.0),
                },
                run.plugin_id.clone(),
            ));
        }

        // Module 4 (`rgb-vegetation-detection`) reports raw `green_coverage` pixel counts
        // plus a `vegetation_mask` PNG rather than a precomputed percentage.
        if run.plugin_id == "rgb-vegetation-detection" {
            if let Some(green_px) = run.metrics.get("green_coverage").and_then(Value::as_u64) {
                if let (Some(w), Some(h)) = (observation.width, observation.height) {
                    let total_px = u64::from(w) * u64::from(h);
                    if total_px > 0 {
                        let pct = (green_px as f64 / total_px as f64 * 100.0).clamp(0.0, 100.0);
                        return Some((
                            VegetationCoverage {
                                sampled_pixels: total_px,
                                vegetation_pixels: green_px.min(total_px),
                                coverage_percent: pct,
                            },
                            run.plugin_id.clone(),
                        ));
                    }
                }
            }
        }
        None
    });

    if let Some((coverage, plugin_id)) = stored {
        return Ok((coverage, format!("plugin:{plugin_id}")));
    }

    let coverage = coverage_from_image_path(Path::new(&observation.file_path))?;
    Ok((coverage, "builtin:exg".to_string()))
}

/// Resolves a binary vegetation mask for spatial change detection from stored plugin artifacts
/// or falls back to ExG pixel classification.
pub fn mask_for_observation(
    state: &AppState,
    observation: &ImageObservation,
    bounds: [f64; 4],
) -> Result<(VegetationMask, String), CommandError> {
    let preferred_artifact = {
        let conn = state.db.lock().map_err(lock_err)?;
        let runs = result_store::latest_for_image(&conn, &observation.image_id.to_string())
            .unwrap_or_default();
        // Prefer Module 4 / Module 5 vegetation mask artifacts whose file still exists on disk.
        let ordered_plugins = [
            "rgb-vegetation-detection",
            "vegetation-coverage-analytics",
            "rgb-landcover-classification",
        ];
        ordered_plugins
            .iter()
            .find_map(|pid| {
                let run = runs.iter().find(|r| r.plugin_id == *pid)?;
                let artifacts = run.artifacts.as_object()?;
                ["vegetation_mask", "mask_image", "mask_raster"]
                    .iter()
                    .find_map(|key| {
                        let path = artifacts.get(*key)?.get("file_path")?.as_str()?;
                        Path::new(path)
                            .is_file()
                            .then(|| (path.to_string(), (*pid).to_string()))
                    })
            })
            .or_else(|| {
                result_store::latest_artifact(
                    &conn,
                    &observation.image_id.to_string(),
                    &["vegetation_mask", "mask_image", "mask_raster"],
                    "image/",
                )
                .ok()
                .flatten()
                .filter(|p| Path::new(p).is_file())
                .map(|p| (p, "plugin".to_string()))
            })
    };

    // Both masks are the photo's own pixel grid, laid over its unrotated box
    // and turned by the camera heading.
    let rotation = observation.heading_deg.unwrap_or(0.0);
    if let Some((path, plugin_id)) = preferred_artifact {
        if let Ok(mask) = mask_from_png(Path::new(&path), bounds) {
            return Ok((
                mask.with_rotation(rotation),
                format!("plugin-mask:{plugin_id}:{path}"),
            ));
        }
    }

    let mask = mask_from_image(Path::new(&observation.file_path), bounds)?;
    Ok((mask.with_rotation(rotation), "builtin:exg".to_string()))
}
