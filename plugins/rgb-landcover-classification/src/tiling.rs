//! Pure sliding-window tiling, RGB normalization, and softmax math (Functional Core).

use crate::types::PreprocessingSpec;

/// Compute deterministic tile start offsets covering `[0, length)`.
pub fn tile_starts(length: usize, tile_size: usize, overlap: usize) -> Vec<usize> {
    if length == 0 || tile_size == 0 || length <= tile_size {
        return vec![0];
    }
    let stride = tile_size.saturating_sub(overlap).max(1);
    let base: Vec<usize> = (0..length.saturating_sub(tile_size))
        .step_by(stride)
        .collect();
    let last = length - tile_size;
    base.iter()
        .copied()
        .chain((base.last().copied() != Some(last)).then_some(last))
        .collect()
}

/// Reference: Pielawski and Wahlby (2020).
/// Weighted overlapping windows for reducing
/// edge effects in patch-based image segmentation.
/// This implementation uses a custom linear ramp.
/// DOI: 10.1371/journal.pone.0229839
/// 2D raised-ramp blending weights (`tile_h * tile_w`) for seamless overlap averaging.
pub fn make_blend_window(tile_h: usize, tile_w: usize, overlap: usize) -> Vec<f32> {
    let ramp = |len: usize| -> Vec<f32> {
        if overlap == 0 || len <= 2 {
            return vec![1.0; len];
        }
        let edge = overlap.min(len / 2).max(1);
        (0..len)
            .map(|i| {
                let d = i.min(len - 1 - i);
                if d < edge {
                    ((d + 1) as f32 / (edge + 1) as f32).max(0.05)
                } else {
                    1.0
                }
            })
            .collect()
    };

    let wy = ramp(tile_h);
    let wx = ramp(tile_w);
    wy.iter()
        .flat_map(|&y| wx.iter().map(move |&x| y * x))
        .collect()
}

/// Normalize packed RGB bytes (`H * W * 3`) into NCHW f32 tensor (`3 * H * W`).
pub fn normalize_rgb_nchw(
    rgb: &[u8],
    width: usize,
    height: usize,
    prep: &PreprocessingSpec,
) -> Vec<f32> {
    let hw = width * height;
    let scale = if prep.scale > 0.0 { prep.scale } else { 255.0 };
    let mean = prep.mean.unwrap_or([0.0, 0.0, 0.0]);
    let std = prep.std.unwrap_or([1.0, 1.0, 1.0]);

    (0..3)
        .flat_map(|c| {
            let m = mean[c];
            let s = if std[c] > 0.0 { std[c] } else { 1.0 };
            (0..hw).map(move |idx| ((rgb[idx * 3 + c] as f32) / scale - m) / s)
        })
        .collect()
}

/// Pure channel-wise softmax over CHW logits (`num_classes * H * W`).
pub fn softmax_chw(logits: &[f32], num_classes: usize, hw: usize) -> Vec<f32> {
    let pixel_norm: Vec<(f32, f32)> = (0..hw)
        .map(|px| {
            let max_val = (0..num_classes)
                .map(|c| logits[c * hw + px])
                .fold(f32::NEG_INFINITY, f32::max);
            let sum = (0..num_classes)
                .map(|c| (logits[c * hw + px] - max_val).exp())
                .sum::<f32>()
                .max(1e-12);
            (max_val, sum)
        })
        .collect();

    (0..num_classes)
        .flat_map(|c| {
            pixel_norm
                .iter()
                .enumerate()
                .map(move |(px, &(max_val, sum))| (logits[c * hw + px] - max_val).exp() / sum)
        })
        .collect()
}
