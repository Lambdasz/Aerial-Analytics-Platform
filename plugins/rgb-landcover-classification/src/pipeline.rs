//! Pure Functional Core composition pipeline (zero I/O, deterministic).

use crate::refinement::{
    apply_confidence_threshold, apply_spectral_refinement, render_rgba_mask, smooth_label_mask,
};
use crate::scale::{resolve_gsd, ScaleMetadata};
use crate::statistics::{calculate_metrics, compute_class_statistics};
use crate::types::{ClassStatistics, ScaleInfo, ValidatedParams};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct CoreOutput {
    pub labels: Vec<u8>,
    pub confidences: Vec<f32>,
    pub rgba_mask: Vec<u8>,
    pub scale: ScaleInfo,
    pub metrics: BTreeMap<String, Value>,
    pub class_statistics: Vec<ClassStatistics>,
}

/// Pure composition: probabilities + RGB -> refined labels, RGBA mask, scale, metrics, statistics.
pub fn run_functional_core(
    raw_probs_chw: &[f32],
    rgb: &[u8],
    analysis_mask: &[bool],
    width: usize,
    height: usize,
    params: &ValidatedParams,
    scale_meta: &ScaleMetadata,
) -> CoreOutput {
    let hw = width * height;
    let num_classes = params.classes.len();

    let refined_probs = if params.spectral_refinement {
        apply_spectral_refinement(raw_probs_chw, rgb, num_classes, hw)
    } else {
        raw_probs_chw.to_vec()
    };

    let (thresholded_labels, confidences) =
        apply_confidence_threshold(&refined_probs, num_classes, hw, params.min_confidence);

    let smoothed_labels = if params.spectral_refinement {
        smooth_label_mask(&thresholded_labels, width, height, num_classes)
    } else {
        thresholded_labels
    };

    let masked_labels: Vec<u8> = smoothed_labels
        .into_iter()
        .zip(analysis_mask.iter())
        .map(|(lbl, &keep)| if keep { lbl } else { 0 })
        .collect();

    let scale = resolve_gsd(params.gsd_m_per_px, scale_meta);
    let metrics = calculate_metrics(&masked_labels, analysis_mask, scale.gsd_m_per_px, &params.classes);
    let class_statistics = compute_class_statistics(
        &masked_labels,
        &confidences,
        analysis_mask,
        scale.gsd_m_per_px,
        &params.classes,
    );
    let rgba_mask = render_rgba_mask(&masked_labels, &params.classes);

    CoreOutput {
        labels: masked_labels,
        confidences,
        rgba_mask,
        scale,
        metrics,
        class_statistics,
    }
}
