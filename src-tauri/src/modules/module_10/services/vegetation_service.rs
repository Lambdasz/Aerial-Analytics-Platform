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

/// Reads a zonation GeoJSON artifact referenced by Module 5.1 runs. I/O helper.
pub fn load_zonation_from_artifacts(runs: &[ImagePluginResult]) -> BTreeMap<String, f64> {
    for run in runs {
        let Some(artifacts) = run.artifacts.as_object() else {
            continue;
        };
        for key in ["plot_coverage", "coverage_zonation"] {
            let Some(path_str) = artifacts
                .get(key)
                .and_then(|a| a.get("file_path"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if let Ok(text) = std::fs::read_to_string(Path::new(path_str)) {
                if let Ok(json_val) = serde_json::from_str::<Value>(&text) {
                    let parsed = parse_zonation_geojson(&json_val);
                    if !parsed.is_empty() {
                        return parsed;
                    }
                }
            }
        }
    }
    BTreeMap::new()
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

    let mut veg_map: BTreeMap<String, f64> = indicators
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
        .collect();

    if veg_map.is_empty() && !zonation_cells.is_empty() {
        veg_map = zonation_cells;
    }

    if veg_map.is_empty() {
        for run in runs {
            if !VEGETATION_PLUGIN_IDS.contains(&run.plugin_id.as_str()) {
                continue;
            }
            if let Some(by_loc) = run
                .metrics
                .get("vegetation_coverage_by_location")
                .and_then(Value::as_object)
            {
                for (loc, val) in by_loc {
                    if let Some(pct) = val
                        .as_f64()
                        .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
                    {
                        veg_map.entry(loc.clone()).or_insert(pct);
                    }
                }
            }
        }
    }

    veg_map
}

/// Resolves whole-image vegetation coverage from stored plugin output on `observation.image_id`
/// or falls back to direct Excess Green (ExG) measurement.
pub fn coverage_for_observation(
    state: &AppState,
    observation: &ImageObservation,
) -> Result<(VegetationCoverage, String), CommandError> {
    let stored = {
        let conn = state.db.lock().map_err(lock_err)?;
        let runs = result_store::latest_for_image(&conn, &observation.image_id.to_string())
            .map_err(storage_err)?;
        VEGETATION_PLUGIN_IDS.iter().find_map(|pid| {
            let run = runs.iter().find(|r| r.plugin_id == *pid)?;
            [
                "coverage_percentage",
                "vegetation_coverage_pct",
                "vegetation_pct",
            ]
            .iter()
            .find_map(|key| run.metrics.get(*key).and_then(Value::as_f64))
            .filter(|v| v.is_finite())
            .map(|pct| (pct.clamp(0.0, 100.0), run.plugin_id.clone()))
        })
    };

    if let Some((percent, plugin_id)) = stored {
        return Ok((
            VegetationCoverage {
                sampled_pixels: 0,
                vegetation_pixels: 0,
                coverage_percent: percent,
            },
            format!("plugin:{plugin_id}"),
        ));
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

    // Both masks are the photo's own pixel grid, laid over its unrotated box
    // and turned by the camera heading.
    let rotation = observation.heading_deg.unwrap_or(0.0);
    if let Some(path) = artifact {
        if let Ok(mask) = mask_from_png(Path::new(&path), bounds) {
            return Ok((mask.with_rotation(rotation), format!("plugin-mask:{path}")));
        }
    }

    let mask = mask_from_image(Path::new(&observation.file_path), bounds)?;
    Ok((mask.with_rotation(rotation), "builtin:exg".to_string()))
}
