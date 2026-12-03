//! Pure cross-module metric extraction for Module 10.
//!
//! Reads stored outputs produced by upstream modules (`plugin_image_result` from
//! Module 2 / Modules 5, 6, 7, 8 and `plot` + `plot_indicator` from Module 9)
//! without re-implementing vegetation zonation, tree detection, or land-cover
//! classification. When upstream plugin data is absent for a given dimension
//! (e.g. no tree detection or land-cover run has been published yet), the
//! extractor returns empty maps and `available = false` rather than fabricating
//! numbers.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::modules::module_09::indicators::IndicatorRecord;
use crate::modules::module_09::plots::PlotRecord;
use crate::plugin_manager::result_store::ImagePluginResult;

/// Canonical land-cover percentage keys emitted by Module 8.1 (`rgb-landcover-classification`).
const LAND_COVER_CLASS_KEYS: [(&str, &str); 5] = [
    ("vegetation_pct", "vegetation"),
    ("bare_soil_pct", "bare_soil"),
    ("water_pct", "water"),
    ("built_up_pct", "built_up"),
    ("other_pct", "other"),
];

/// Extracted upstream plugin metrics for one observation session.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPluginSnapshot {
    /// Per-location vegetation coverage (`0..=100`), keyed by plot name or zonation `cell_id`.
    pub vegetation_by_location: BTreeMap<String, f64>,
    /// Per-location dominant land-cover class from Module 8.1.
    pub land_cover_by_location: BTreeMap<String, String>,
    /// Per-location detected tree count from Module 7.
    pub tree_count_by_location: BTreeMap<String, u32>,
    /// Plugin IDs that contributed data for this session.
    pub contributing_plugins: Vec<String>,
}

/// Pure helper: derives the dominant land-cover class from a Module 8.1 metrics JSON object.
///
/// Checks explicit string keys (`dominant_class`, `land_cover_class`) first, then selects
/// the class with the highest positive percentage among Module 8.1's `*_pct` outputs.
pub fn extract_dominant_land_cover(metrics: &Value) -> Option<String> {
    let obj = metrics.as_object()?;

    for explicit_key in ["dominant_class", "land_cover_class", "land_cover"] {
        if let Some(label) = obj
            .get(explicit_key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(label.to_string());
        }
    }

    LAND_COVER_CLASS_KEYS
        .iter()
        .filter_map(|(metric_key, class_name)| {
            let pct = obj.get(*metric_key).and_then(Value::as_f64)?;
            (pct.is_finite() && pct > 0.0).then_some((*class_name, pct))
        })
        .max_by(|(_, left_pct), (_, right_pct)| {
            left_pct
                .partial_cmp(right_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(class_name, _)| class_name.to_string())
}

/// Pure helper: extracts a non-negative integer tree count from a Module 7 metrics JSON object.
pub fn extract_tree_count(metrics: &Value) -> Option<u32> {
    let obj = metrics.as_object()?;
    for key in ["tree_count", "detected_trees"] {
        if let Some(raw) = obj.get(key) {
            if let Some(u) = raw.as_u64() {
                return u32::try_from(u).ok();
            }
            if let Some(f) = raw.as_f64() {
                if f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= f64::from(u32::MAX) {
                    return Some(f as u32);
                }
            }
        }
    }
    None
}

/// Pure helper: parses a Module 5.1 `coverage_zonation` or `plot_coverage` GeoJSON
/// `FeatureCollection` into a sorted `location_id -> coverage_percentage` map.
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

/// Reads a zonation GeoJSON file from disk when referenced by a Module 5.1 artifact. I/O helper.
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

/// Pure builder: combines stored `ImagePluginResult` rows (Module 2) and session-scoped
/// Module 9 `PlotRecord` + `IndicatorRecord` rows into a [`SessionPluginSnapshot`].
pub fn build_session_snapshot(
    session_id: &str,
    runs: &[ImagePluginResult],
    plots: &[PlotRecord],
    indicators: &[IndicatorRecord],
    zonation_cells: BTreeMap<String, f64>,
) -> SessionPluginSnapshot {
    let plot_names: BTreeMap<String, String> = plots
        .iter()
        .filter(|plot| {
            plot.session_id
                .as_deref()
                .is_none_or(|sid| sid == session_id)
        })
        .map(|plot| (plot.id.clone(), plot.name.clone()))
        .collect();

    // 1. Fold per-plot indicators tied to plots scoped to this session (when session_id is set on PlotRecord).
    let session_scoped_plots: BTreeMap<String, String> = plots
        .iter()
        .filter(|plot| plot.session_id.as_deref() == Some(session_id))
        .map(|plot| (plot.id.clone(), plot.name.clone()))
        .collect();

    let (mut veg_map, lc_parts, mut tree_map) = indicators
        .iter()
        .filter_map(|ind| {
            session_scoped_plots
                .get(&ind.plot_id)
                .map(|plot_label| (plot_label.clone(), ind))
        })
        .fold(
            (
                BTreeMap::<String, f64>::new(),
                BTreeMap::<String, BTreeMap<String, f64>>::new(),
                BTreeMap::<String, u32>::new(),
            ),
            |(mut v_acc, mut lc_acc, mut t_acc), (label, ind)| {
                match ind.indicator.as_str() {
                    "coverage_percentage" | "vegetation_coverage_pct" => {
                        if let Some(val) = ind
                            .value
                            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
                        {
                            v_acc.entry(label).or_insert(val);
                        }
                    }
                    "tree_count" => {
                        if let Some(val) = ind.value.filter(|v| v.is_finite() && *v >= 0.0) {
                            t_acc.entry(label).or_insert(val.round() as u32);
                        }
                    }
                    "vegetation_pct" | "bare_soil_pct" | "water_pct" | "built_up_pct"
                    | "other_pct" => {
                        if let Some(val) = ind.value.filter(|v| v.is_finite() && *v > 0.0) {
                            lc_acc
                                .entry(label)
                                .or_default()
                                .insert(ind.indicator.clone(), val);
                        }
                    }
                    "land_cover_class" | "dominant_class" => {
                        if let Some(txt) =
                            ind.text_value.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            lc_acc
                                .entry(label)
                                .or_default()
                                .insert(format!("explicit:{}", txt.trim()), 101.0);
                        }
                    }
                    _ => {}
                }
                (v_acc, lc_acc, t_acc)
            },
        );

    let mut lc_map: BTreeMap<String, String> = lc_parts
        .into_iter()
        .filter_map(|(label, class_scores)| {
            if let Some((explicit_key, _)) = class_scores
                .iter()
                .find(|(k, _)| k.starts_with("explicit:"))
            {
                return Some((
                    label,
                    explicit_key.trim_start_matches("explicit:").to_string(),
                ));
            }
            LAND_COVER_CLASS_KEYS
                .iter()
                .filter_map(|(k, cname)| class_scores.get(*k).map(|score| (*cname, *score)))
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(cname, _)| (label, cname.to_string()))
        })
        .collect();

    // 2. Merge Module 5.1 GeoJSON zonation cells or per-location metric maps when no plot-scoped coverage was recorded.
    if veg_map.is_empty() && !zonation_cells.is_empty() {
        veg_map = zonation_cells;
    }

    if veg_map.is_empty() {
        for run in runs {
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

    if lc_map.is_empty() {
        for run in runs {
            if let Some(by_loc) = run
                .metrics
                .get("land_cover_classes")
                .and_then(Value::as_object)
            {
                for (loc, val) in by_loc {
                    if let Some(cls) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        lc_map.entry(loc.clone()).or_insert_with(|| cls.to_string());
                    }
                }
            }
        }
    }

    if tree_map.is_empty() {
        for run in runs {
            if let Some(by_loc) = run.metrics.get("tree_counts").and_then(Value::as_object) {
                for (loc, val) in by_loc {
                    if let Some(cnt) =
                        val.as_u64()
                            .and_then(|u| u32::try_from(u).ok())
                            .or_else(|| {
                                val.as_f64()
                                    .filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0)
                                    .map(|f| f as u32)
                            })
                    {
                        tree_map.entry(loc.clone()).or_insert(cnt);
                    }
                }
            }
        }
    }

    // 3. Fall back to image-level `plugin_image_result` rows under the canonical `"Session Area"` key
    //    so single-image plugin runs from Module 5, 7, and 8 are still compared across sessions.
    let area_key = if plot_names.len() == 1 {
        plot_names
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| "Session Area".to_string())
    } else {
        "Session Area".to_string()
    };

    if veg_map.is_empty() {
        if let Some(cov) = runs.iter().find_map(|run| {
            ["coverage_percentage", "vegetation_coverage_pct"]
                .iter()
                .find_map(|k| run.metrics.get(*k).and_then(Value::as_f64))
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
        }) {
            veg_map.insert(area_key.clone(), cov);
        }
    }

    if lc_map.is_empty() {
        if let Some(dominant) = runs
            .iter()
            .find_map(|run| extract_dominant_land_cover(&run.metrics))
        {
            lc_map.insert(area_key.clone(), dominant);
        }
    }

    if tree_map.is_empty() {
        if let Some(count) = runs.iter().find_map(|run| extract_tree_count(&run.metrics)) {
            tree_map.insert(area_key, count);
        }
    }

    let contributing_plugins: Vec<String> = runs
        .iter()
        .map(|r| r.plugin_id.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    SessionPluginSnapshot {
        vegetation_by_location: veg_map,
        land_cover_by_location: lc_map,
        tree_count_by_location: tree_map,
        contributing_plugins,
    }
}

/// Pure helper: retains only keys shared by both `before` and `after` maps so
/// partial plot coverage across flights can still compare the common locations.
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample_run(plugin_id: &str, metrics: Value) -> ImagePluginResult {
        ImagePluginResult {
            id: "r1".to_string(),
            image_id: "img1".to_string(),
            session_id: Some("s1".to_string()),
            plugin_id: plugin_id.to_string(),
            execution_id: Some("exec1".to_string()),
            metrics,
            artifacts: json!({}),
            created_at: "2026-03-10T08:00:00Z".to_string(),
        }
    }

    #[test]
    fn extracts_dominant_land_cover_from_module8_percentages() {
        let metrics = json!({
            "vegetation_pct": 22.5,
            "bare_soil_pct": 14.0,
            "built_up_pct": 63.5,
            "water_pct": 0.0
        });
        assert_eq!(
            extract_dominant_land_cover(&metrics),
            Some("built_up".to_string())
        );
        assert_eq!(extract_dominant_land_cover(&json!({})), None);
    }

    #[test]
    fn extracts_tree_count_from_module7_metrics() {
        assert_eq!(extract_tree_count(&json!({ "tree_count": 48 })), Some(48));
        assert_eq!(extract_tree_count(&json!({ "other": 12 })), None);
    }

    #[test]
    fn parses_module5_zonation_geojson_cells() {
        let geojson = json!({
            "type": "FeatureCollection",
            "features": [
                { "type": "Feature", "properties": { "cell_id": "r1c1", "coverage_percentage": 64.2 } },
                { "type": "Feature", "properties": { "cell_id": "r1c2", "coverage_percentage": 41.8 } }
            ]
        });
        let map = parse_zonation_geojson(&geojson);
        assert_eq!(map.get("r1c1"), Some(&64.2));
        assert_eq!(map.get("r1c2"), Some(&41.8));
    }

    #[test]
    fn builds_snapshot_without_inventing_missing_dimensions() {
        let runs = vec![sample_run(
            "tree-detection",
            json!({ "tree_count": 32, "avg_confidence": 0.91 }),
        )];
        let snap = build_session_snapshot("s1", &runs, &[], &[], BTreeMap::new());
        assert_eq!(snap.tree_count_by_location.get("Session Area"), Some(&32));
        assert!(snap.land_cover_by_location.is_empty());
        assert!(snap.vegetation_by_location.is_empty());
    }
}
