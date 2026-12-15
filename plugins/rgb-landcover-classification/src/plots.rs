//! Pure plot-based land-cover analysis, auto-grid division, and cross-plot comparison.

use crate::geo::{rasterize_geometry_mask, GeoReference};
use crate::statistics::compute_class_statistics;
use crate::types::{ClassSpec, ClassStatistics, PluginError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotSpec {
    pub plot_id: String,
    pub name: String,
    pub geometry: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotResult {
    pub plot_id: String,
    pub name: String,
    pub total_pixels: usize,
    pub total_area_m2: Option<f64>,
    pub dominant_class: Option<String>,
    pub classes: Vec<ClassStatistics>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassComparison {
    pub min_pct: f64,
    pub max_pct: f64,
    pub mean_pct: f64,
    pub range_pct: f64,
    pub highest_plot: String,
    pub lowest_plot: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotComparison {
    pub by_class: BTreeMap<String, ClassComparison>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotAnalysisReport {
    pub plot_count: usize,
    pub plots: Vec<PlotResult>,
    pub comparison: PlotComparison,
}

/// Pure parser for `plots_json` (GeoJSON FeatureCollection or list of plot objects).
pub fn parse_plots(raw: &str) -> Result<Vec<PlotSpec>, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let parsed: Value = serde_json::from_str(trimmed)
        .map_err(|e| PluginError::InvalidParameter(format!("plots_json is invalid JSON: {e}")))?;

    let entries: Vec<&Value> = match &parsed {
        Value::Object(obj) => {
            if obj.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
                return Err(PluginError::InvalidParameter(
                    "plots_json must be a GeoJSON FeatureCollection or a list of plot objects"
                        .into(),
                ));
            }
            obj.get("features")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    PluginError::InvalidParameter("plots_json FeatureCollection missing features".into())
                })?
                .iter()
                .collect()
        }
        Value::Array(arr) => arr.iter().collect(),
        _ => {
            return Err(PluginError::InvalidParameter(
                "plots_json must be a GeoJSON FeatureCollection or a list of plot objects".into(),
            ))
        }
    };

    let specs: Vec<PlotSpec> = entries
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let obj = item.as_object().ok_or_else(|| {
                PluginError::InvalidParameter("each plot entry in plots_json must be an object".into())
            })?;
            let props = obj.get("properties").and_then(Value::as_object);
            let plot_id = obj
                .get("plot_id")
                .or_else(|| obj.get("id"))
                .or_else(|| props.and_then(|p| p.get("plot_id").or_else(|| p.get("id"))))
                .and_then(|v| match v {
                    Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| format!("plot_{}", idx + 1));

            let name = obj
                .get("name")
                .or_else(|| props.and_then(|p| p.get("name")))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| plot_id.clone());

            let geometry = obj
                .get("geometry")
                .cloned()
                .ok_or_else(|| {
                    PluginError::InvalidParameter(format!("plot '{plot_id}' missing geometry"))
                })?;

            Ok(PlotSpec {
                plot_id,
                name,
                geometry,
            })
        })
        .collect::<Result<Vec<_>, PluginError>>()?;

    if let Some(dup) = specs.iter().enumerate().find_map(|(i, spec)| {
        specs[..i]
            .iter()
            .any(|prev| prev.plot_id == spec.plot_id)
            .then_some(spec.plot_id.as_str())
    }) {
        return Err(PluginError::InvalidParameter(format!(
            "duplicate plot id in plots_json: '{dup}'"
        )));
    }

    Ok(specs)
}

/// Pure auto-grid generator dividing an image into `rows * cols` sub-areas.
pub fn build_grid_plots(
    width: usize,
    height: usize,
    rows: usize,
    cols: usize,
    georef: Option<&GeoReference>,
) -> Vec<PlotSpec> {
    if width == 0 || height == 0 || rows == 0 || cols == 0 {
        return Vec::new();
    }

    (0..rows)
        .flat_map(|r| {
            (0..cols).map(move |c| {
                let (x0, x1, y0, y1) = match georef {
                    Some(g) => {
                        let [min_lon, min_lat, max_lon, max_lat] = g.bounds;
                        let dx = (max_lon - min_lon) / cols as f64;
                        let dy = (max_lat - min_lat) / rows as f64;
                        (
                            min_lon + c as f64 * dx,
                            min_lon + (c + 1) as f64 * dx,
                            max_lat - (r + 1) as f64 * dy,
                            max_lat - r as f64 * dy,
                        )
                    }
                    None => {
                        let dx = width as f64 / cols as f64;
                        let dy = height as f64 / rows as f64;
                        (
                            c as f64 * dx,
                            (c + 1) as f64 * dx,
                            r as f64 * dy,
                            (r + 1) as f64 * dy,
                        )
                    }
                };
                let plot_id = format!("grid_r{}_c{}", r + 1, c + 1);
                let name = format!("Grid R{} C{}", r + 1, c + 1);
                PlotSpec {
                    plot_id,
                    name,
                    geometry: json!({
                        "type": "Polygon",
                        "coordinates": [[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]]
                    }),
                }
            })
        })
        .collect()
}

/// Pure plot-level land-cover composition and cross-plot comparison.
#[allow(clippy::too_many_arguments)]
pub fn analyze_plots(
    labels: &[u8],
    confidences: &[f32],
    analysis_mask: &[bool],
    plots: &[PlotSpec],
    classes: &[ClassSpec],
    gsd_m_per_px: Option<f64>,
    width: usize,
    height: usize,
    georef: Option<&GeoReference>,
) -> Result<PlotAnalysisReport, PluginError> {
    let gsd_val = gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite());

    // Reference: Esri, How Zonal Statistics Tools Work.
    // Plot-level raster statistics are computed by
    // intersecting geometry masks with the analysis mask.
    // https://doc.esri.com/en/arcgis-online/latest/analyze/how-zonal-statistics-works.html
    let plot_results: Vec<PlotResult> = plots
        .iter()
        .map(|plot| {
            let geom_mask = rasterize_geometry_mask(&plot.geometry, width, height, georef)?;
            let combined: Vec<bool> = geom_mask
                .iter()
                .zip(analysis_mask.iter())
                .map(|(&g, &a)| g && a)
                .collect();

            let total_pixels = combined.iter().filter(|&&m| m).count();
            let total_area_m2 = gsd_val.map(|g| round4(total_pixels as f64 * g * g));
            let cls_stats =
                compute_class_statistics(labels, confidences, &combined, gsd_val, classes);

            let dominant_class = cls_stats
                .iter()
                .filter(|c| c.pixels > 0)
                .max_by_key(|c| c.pixels)
                .map(|c| c.name.clone());

            Ok(PlotResult {
                plot_id: plot.plot_id.clone(),
                name: plot.name.clone(),
                total_pixels,
                total_area_m2,
                dominant_class,
                classes: cls_stats,
            })
        })
        .collect::<Result<Vec<_>, PluginError>>()?;

    let by_class: BTreeMap<String, ClassComparison> = if plot_results.is_empty() {
        BTreeMap::new()
    } else {
        classes
            .iter()
            .filter_map(|cls| {
                let entries: Vec<(&str, f64)> = plot_results
                    .iter()
                    .filter_map(|pr| {
                        pr.classes
                            .iter()
                            .find(|c| c.name == cls.name)
                            .map(|c| (pr.plot_id.as_str(), c.percent))
                    })
                    .collect();
                if entries.is_empty() {
                    return None;
                }
                let (high_id, max_pct) = entries
                    .iter()
                    .copied()
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                let (low_id, min_pct) = entries
                    .iter()
                    .copied()
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                let mean_pct = round4(
                    entries.iter().map(|(_, p)| *p).sum::<f64>() / entries.len() as f64,
                );
                Some((
                    cls.name.clone(),
                    ClassComparison {
                        min_pct,
                        max_pct,
                        mean_pct,
                        range_pct: round4(max_pct - min_pct),
                        highest_plot: high_id.to_string(),
                        lowest_plot: low_id.to_string(),
                    },
                ))
            })
            .collect()
    };

    Ok(PlotAnalysisReport {
        plot_count: plot_results.len(),
        plots: plot_results,
        comparison: PlotComparison { by_class },
    })
}
