#![allow(dead_code)]

//! Strict Module 7 (`tree-detection-counting`) validation and temporal tree-count comparison.
//!
//! Enforces every agreed Module 7 -> Module 10 rule:
//! - Filters strictly by `plugin_id == "tree-detection-counting"` and exact representative `image_id`.
//! - Accepts only `execution_status == "success"` (rejects `"warning"` and missing status).
//! - Rejects `model_name == "stub"` placeholder detections.
//! - Requires matching `model_name` and matching `confidence_threshold` between Before and After.
//! - Distinguishes valid `tree_count == 0` from unavailable data (never fabricates fallback numbers).
//! - Compares `tree_density` with normalized `per_ha` / `per_m2` units when `analysis_area_m2` differs.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::modules::module_10::analysis::{
    calculate_tree_count_changes, summarize_tree_count_changes, TreeCountChange, TreeCountSummary,
    TREE_COUNT_UNIT,
};
use crate::modules::module_10::errors::TreeComparisonError;
use crate::modules::module_10::models::change_result::{
    DensityUnit, TreeDensityComparison, TypedMetricDelta, ValidatedTreeRun,
};
use crate::plugin_manager::result_store::ImagePluginResult;

/// Canonical plugin ID of Module 7.
pub const TREE_DETECTION_PLUGIN_ID: &str = "tree-detection-counting";

/// Output of comparing validated Module 7 tree-count runs.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeComparisonBundle {
    /// Tree count changes per location.
    pub changes: Vec<TreeCountChange>,
    /// Summary of the changes.
    pub summary: TreeCountSummary,
    /// Tree density comparison, when both runs report a density.
    pub density: Option<TreeDensityComparison>,
    /// Tree count change as a typed metric.
    pub metric_delta: TypedMetricDelta,
}

/// Outcome of evaluating Module 7 results for a Before/After image pair.
#[derive(Debug, Clone, PartialEq)]
pub enum TreeEvaluationOutcome {
    /// Both runs are valid; holds the comparison.
    Available(Box<TreeComparisonBundle>),
    /// The comparison cannot be made.
    Unavailable {
        /// Why the comparison cannot be made.
        reason: String,
    },
}

fn parse_u32_metric(value: Option<&Value>) -> Option<u32> {
    let raw = value?;
    if let Some(u) = raw.as_u64() {
        return u32::try_from(u).ok();
    }
    if let Some(f) = raw.as_f64() {
        if f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= f64::from(u32::MAX) {
            return Some(f as u32);
        }
    }
    None
}

/// Parses and validates a single image's Module 7 (`tree-detection-counting`) result. Pure.
pub fn parse_and_validate_tree_run(
    side: &'static str,
    expected_image_id: &str,
    run: &ImagePluginResult,
) -> Result<ValidatedTreeRun, TreeComparisonError> {
    if run.plugin_id != TREE_DETECTION_PLUGIN_ID || run.image_id != expected_image_id {
        return Err(TreeComparisonError::MissingResult {
            side,
            image_id: expected_image_id.to_string(),
        });
    }

    let obj = run
        .metrics
        .as_object()
        .ok_or(TreeComparisonError::InvalidMetric {
            side,
            field: "metrics",
        })?;

    let execution_status = obj
        .get("execution_status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(TreeComparisonError::InvalidMetric {
            side,
            field: "execution_status",
        })?;

    if execution_status != "success" {
        return Err(TreeComparisonError::NonSuccessStatus {
            side,
            status: execution_status.to_string(),
        });
    }

    let model_name = obj
        .get("model_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(TreeComparisonError::InvalidMetric {
            side,
            field: "model_name",
        })?;

    if model_name.eq_ignore_ascii_case("stub") {
        return Err(TreeComparisonError::StubDetectorRejected { side });
    }

    let confidence_threshold = obj
        .get("confidence_threshold")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or(TreeComparisonError::InvalidMetric {
            side,
            field: "confidence_threshold",
        })?;

    let tree_count =
        parse_u32_metric(obj.get("tree_count")).ok_or(TreeComparisonError::InvalidMetric {
            side,
            field: "tree_count",
        })?;

    let analysis_area_m2 = obj
        .get("analysis_area_m2")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);

    let tree_density = obj
        .get("tree_density")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);

    let tree_density_unit = match obj.get("tree_density_unit").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => Some(DensityUnit::parse(raw)?),
        _ => None,
    };

    Ok(ValidatedTreeRun {
        image_id: run.image_id.clone(),
        plugin_id: run.plugin_id.clone(),
        execution_status: execution_status.to_string(),
        model_name: model_name.to_string(),
        confidence_threshold,
        tree_count,
        analysis_area_m2,
        tree_density,
        tree_density_unit,
    })
}

fn compute_density_comparison(
    before: &ValidatedTreeRun,
    after: &ValidatedTreeRun,
) -> Option<TreeDensityComparison> {
    let before_area = before.analysis_area_m2?;
    let after_area = after.analysis_area_m2?;
    let area_differs = (before_area - after_area).abs() > 0.01;

    let target_unit = before.tree_density_unit.or(after.tree_density_unit)?;
    let before_unit = before.tree_density_unit.unwrap_or(target_unit);
    let after_unit = after.tree_density_unit.unwrap_or(target_unit);

    let raw_before_density = before.tree_density?;
    let raw_after_density = after.tree_density?;

    let round_4 = |val: f64| (val * 10_000.0).round_ties_even() / 10_000.0;
    let before_density = round_4(DensityUnit::convert(
        raw_before_density,
        before_unit,
        target_unit,
    ));
    let after_density = round_4(DensityUnit::convert(
        raw_after_density,
        after_unit,
        target_unit,
    ));
    let density_delta = round_4(after_density - before_density);

    Some(TreeDensityComparison {
        before_area_m2: before_area,
        after_area_m2: after_area,
        area_differs,
        before_density,
        after_density,
        density_delta,
        unit: target_unit.as_str().to_string(),
    })
}

/// Compares two already-validated Module 7 runs for fairness and computes tree count + density deltas. Pure.
pub fn compare_validated_tree_runs(
    location_label: &str,
    before: &ValidatedTreeRun,
    after: &ValidatedTreeRun,
) -> Result<TreeComparisonBundle, TreeComparisonError> {
    if !before.model_name.eq_ignore_ascii_case(&after.model_name) {
        return Err(TreeComparisonError::ModelMismatch {
            before: before.model_name.clone(),
            after: after.model_name.clone(),
        });
    }

    if (before.confidence_threshold - after.confidence_threshold).abs() > 1e-6 {
        return Err(TreeComparisonError::ConfidenceThresholdMismatch {
            before: before.confidence_threshold,
            after: after.confidence_threshold,
        });
    }

    let before_map = BTreeMap::from([(location_label.to_string(), before.tree_count)]);
    let after_map = BTreeMap::from([(location_label.to_string(), after.tree_count)]);
    let changes = calculate_tree_count_changes(&before_map, &after_map).map_err(|_| {
        TreeComparisonError::InvalidMetric {
            side: "Before/After",
            field: "tree_count",
        }
    })?;
    let summary = summarize_tree_count_changes(&changes);
    let density = compute_density_comparison(before, after);

    let direction = changes
        .first()
        .map(|entry| entry.direction.label().to_string())
        .unwrap_or_else(|| "tetap".to_string());

    let metric_delta = TypedMetricDelta {
        metric: "tree_count".to_string(),
        unit: TREE_COUNT_UNIT.to_string(),
        before: before.tree_count as f64,
        after: after.tree_count as f64,
        delta: summary.net_change as f64,
        direction,
    };

    Ok(TreeComparisonBundle {
        changes,
        summary,
        density,
        metric_delta,
    })
}

/// Evaluates Module 7 (`tree-detection-counting`) results strictly for the representative
/// `before_image_id` and `after_image_id`. Other plugins and other images in
fn find_representative_m7_run<'a>(
    runs: &'a [ImagePluginResult],
    expected_img: &str,
) -> Option<&'a ImagePluginResult> {
    runs.iter()
        .find(|r| r.plugin_id == TREE_DETECTION_PLUGIN_ID && r.image_id == expected_img)
}

/// Evaluates tree count & normalized density changes between exact representative images.
/// Any other plugin or non-representative image results elsewhere in
/// the session are ignored so double counting or fake counts never occur. Pure.
pub fn evaluate_session_pair_trees(
    location_label: &str,
    before_image_id: &str,
    before_runs: &[ImagePluginResult],
    after_image_id: &str,
    after_runs: &[ImagePluginResult],
) -> TreeEvaluationOutcome {
    let Some(before_raw) = find_representative_m7_run(before_runs, before_image_id) else {
        return TreeEvaluationOutcome::Unavailable {
            reason: TreeComparisonError::MissingResult {
                side: "Before",
                image_id: before_image_id.to_string(),
            }
            .to_string(),
        };
    };

    let Some(after_raw) = find_representative_m7_run(after_runs, after_image_id) else {
        return TreeEvaluationOutcome::Unavailable {
            reason: TreeComparisonError::MissingResult {
                side: "After",
                image_id: after_image_id.to_string(),
            }
            .to_string(),
        };
    };

    let before_validated = match parse_and_validate_tree_run("Before", before_image_id, before_raw)
    {
        Ok(valid) => valid,
        Err(err) => {
            return TreeEvaluationOutcome::Unavailable {
                reason: err.to_string(),
            };
        }
    };

    let after_validated = match parse_and_validate_tree_run("After", after_image_id, after_raw) {
        Ok(valid) => valid,
        Err(err) => {
            return TreeEvaluationOutcome::Unavailable {
                reason: err.to_string(),
            };
        }
    };

    match compare_validated_tree_runs(location_label, &before_validated, &after_validated) {
        Ok(bundle) => TreeEvaluationOutcome::Available(Box::new(bundle)),
        Err(err) => TreeEvaluationOutcome::Unavailable {
            reason: err.to_string(),
        },
    }
}
