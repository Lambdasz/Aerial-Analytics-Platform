#![allow(dead_code)]

//! Land-cover classification extraction from Module 8.1 and Module 9 outputs (Module 10.4).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::modules::module_09::{indicators::IndicatorRecord, plots::PlotRecord};
use crate::plugin_manager::result_store::ImagePluginResult;

const LAND_COVER_CLASS_KEYS: [(&str, &str); 5] = [
    ("vegetation_pct", "vegetation"),
    ("bare_soil_pct", "bare_soil"),
    ("water_pct", "water"),
    ("built_up_pct", "built_up"),
    ("other_pct", "other"),
];

const LAND_COVER_PLUGIN_IDS: [&str; 2] = [
    "rgb-landcover-classification",
    "rgb-land-cover-classification",
];

/// Derives the dominant land-cover class from Module 8.1 metrics JSON. Pure.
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

/// Extracts per-location dominant land-cover classes for a single image's runs and session plots. Pure.
pub fn extract_session_land_cover_map(
    session_id: &str,
    runs: &[ImagePluginResult],
    plots: &[PlotRecord],
    indicators: &[IndicatorRecord],
) -> BTreeMap<String, String> {
    let session_plots: BTreeMap<String, String> = plots
        .iter()
        .filter(|plot| plot.session_id.as_deref() == Some(session_id))
        .map(|plot| (plot.id.clone(), plot.name.clone()))
        .collect();

    let lc_parts = indicators
        .iter()
        .filter_map(|ind| {
            session_plots
                .get(&ind.plot_id)
                .map(|label| (label.clone(), ind))
        })
        .fold(
            BTreeMap::<String, BTreeMap<String, f64>>::new(),
            |mut acc, (label, ind)| {
                match ind.indicator.as_str() {
                    "vegetation_pct" | "bare_soil_pct" | "water_pct" | "built_up_pct"
                    | "other_pct" => {
                        if let Some(val) = ind.value.filter(|v| v.is_finite() && *v > 0.0) {
                            acc.entry(label)
                                .or_default()
                                .insert(ind.indicator.clone(), val);
                        }
                    }
                    "land_cover_class" | "dominant_class" => {
                        if let Some(txt) =
                            ind.text_value.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            acc.entry(label)
                                .or_default()
                                .insert(format!("explicit:{}", txt.trim()), 101.0);
                        }
                    }
                    _ => {}
                }
                acc
            },
        );

    let mut lc_map: BTreeMap<String, String> = lc_parts
        .into_iter()
        .filter_map(|(label, scores)| {
            if let Some((explicit_key, _)) = scores.iter().find(|(k, _)| k.starts_with("explicit:"))
            {
                return Some((
                    label,
                    explicit_key.trim_start_matches("explicit:").to_string(),
                ));
            }
            LAND_COVER_CLASS_KEYS
                .iter()
                .filter_map(|(k, cname)| scores.get(*k).map(|score| (*cname, *score)))
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(cname, _)| (label, cname.to_string()))
        })
        .collect();

    if lc_map.is_empty() {
        for run in runs {
            if !LAND_COVER_PLUGIN_IDS.contains(&run.plugin_id.as_str()) {
                continue;
            }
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

    if lc_map.is_empty() {
        if let Some(dominant) = runs
            .iter()
            .filter(|run| LAND_COVER_PLUGIN_IDS.contains(&run.plugin_id.as_str()))
            .find_map(|run| extract_dominant_land_cover(&run.metrics))
        {
            lc_map.insert("Session Area".to_string(), dominant);
        }
    }

    lc_map
}
