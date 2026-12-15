//! Pure functional metrics & per-class statistics using iterator combinators.

use crate::types::{default_classes, ClassSpec, ClassStatistics};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

/// Pure calculation of Module 8 standard contract metrics (`*_pct`, `*_area_m2`, `unclassified_pct`, etc.).
pub fn calculate_metrics(
    labels: &[u8],
    analysis_mask: &[bool],
    gsd_m_per_px: Option<f64>,
    classes: &[ClassSpec],
) -> BTreeMap<String, Value> {
    let selected: Vec<u8> = labels
        .iter()
        .zip(analysis_mask.iter())
        .filter_map(|(&lbl, &keep)| keep.then_some(lbl))
        .collect();

    let total = selected.len();
    let gsd_val = gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite());

    let counts_by_id: HashMap<u8, usize> = std::iter::once(0u8)
        .chain(classes.iter().map(|c| c.id))
        .map(|id| (id, selected.iter().filter(|&&lbl| lbl == id).count()))
        .collect();

    let id_by_name: HashMap<&str, u8> = classes
        .iter()
        .map(|c| (c.name.as_str(), c.id))
        .collect();

    let unclassified = counts_by_id.get(&0).copied().unwrap_or(0);
    let uncl_pct = if total > 0 {
        round4((unclassified as f64 / total as f64) * 100.0)
    } else {
        0.0
    };

    default_classes()
        .into_iter()
        .flat_map(|std_cls| {
            let cid = id_by_name.get(std_cls.name.as_str()).copied();
            let pct_val = match (total, cid) {
                (t, Some(id)) if t > 0 => {
                    let cnt = counts_by_id.get(&id).copied().unwrap_or(0);
                    json!(round4((cnt as f64 / t as f64) * 100.0))
                }
                _ => Value::Null,
            };
            let area_val = match (cid, gsd_val) {
                (Some(id), Some(g)) => {
                    let cnt = counts_by_id.get(&id).copied().unwrap_or(0);
                    json!(round4(cnt as f64 * g * g))
                }
                _ => Value::Null,
            };
            [
                (format!("{}_pct", std_cls.name), pct_val),
                (format!("{}_area_m2", std_cls.name), area_val),
            ]
        })
        .chain([
            ("unclassified_pct".to_string(), json!(uncl_pct)),
            ("total_pixels_analyzed".to_string(), json!(total)),
            (
                "gsd_m_per_px".to_string(),
                gsd_val.map_or(Value::Null, |g| json!(g)),
            ),
        ])
        .collect()
}

/// Reference: Esri, Tabulate Area (Spatial Analyst).
/// Class area is estimated from pixel count and
/// ground sampling distance: Area = N * GSD^2.
/// Assumes square pixels with uniform ground area.
/// https://doc.esri.com/en/arcgis-pro/latest/tool-reference/spatial-analyst/tabulate-area.html
/// Pure per-class breakdown with pixel count, percentage, area_m2, and mean confidence.
pub fn compute_class_statistics(
    labels: &[u8],
    confidences: &[f32],
    analysis_mask: &[bool],
    gsd_m_per_px: Option<f64>,
    classes: &[ClassSpec],
) -> Vec<ClassStatistics> {
    let total = analysis_mask.iter().filter(|&&m| m).count();
    let gsd_val = gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite());

    classes
        .iter()
        .map(|cls| {
            let (pixels, conf_sum) = labels
                .iter()
                .zip(confidences.iter())
                .zip(analysis_mask.iter())
                .filter(|&((&lbl, _), &keep)| keep && lbl == cls.id)
                .fold((0usize, 0.0f64), |(cnt, sum), ((_, &conf), _)| {
                    (cnt + 1, sum + conf as f64)
                });

            let percent = if total > 0 {
                round4((pixels as f64 / total as f64) * 100.0)
            } else {
                0.0
            };
            let area_m2 = gsd_val.map(|g| round4(pixels as f64 * g * g));
            let mean_confidence = (pixels > 0).then(|| round4(conf_sum / pixels as f64));

            ClassStatistics {
                id: cls.id,
                name: cls.name.clone(),
                color: cls.color.clone(),
                pixels,
                percent,
                area_m2,
                mean_confidence,
            }
        })
        .collect()
}
