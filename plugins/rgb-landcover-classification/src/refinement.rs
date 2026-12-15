//! Pure per-pixel spectral refinement, confidence thresholding, smoothing, and RGBA rendering.

use crate::params::parse_hex_rgb;
use crate::types::ClassSpec;
use std::collections::HashMap;

/// Refine per-pixel class probabilities (`5 * H * W`, CHW) using RGB spectral indices.
/// Suppresses false water predictions on bright roofs/soil and sharpens vegetation/built-up separation.
pub fn apply_spectral_refinement(
    probs: &[f32],
    rgb: &[u8],
    num_classes: usize,
    hw: usize,
) -> Vec<f32> {
    if num_classes < 5 {
        return probs.to_vec();
    }

    // Reference: Woebbecke et al. (1995).
    // Excess Green Index (ExG = 2G - R - B)
    // for vegetation discrimination.
    // DOI: 10.13031/2013.27838
    let refined_pixels: Vec<[f32; 5]> = (0..hw)
        .map(|px| {
            let r = rgb[px * 3] as f32 / 255.0;
            let g = rgb[px * 3 + 1] as f32 / 255.0;
            let b = rgb[px * 3 + 2] as f32 / 255.0;
            let brightness = (r + g + b) / 3.0;
            let exg = 2.0 * g - r - b;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1e-6 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };

            // 0: vegetation, 1: bare_soil, 2: water, 3: built_up, 4: other
            let p = [
                probs[px],
                probs[hw + px],
                probs[2 * hw + px],
                probs[3 * hw + px],
                probs[4 * hw + px],
            ];

            let adjusted = if exg > 0.12 && g > r && g > b {
                // Strong green vegetation signal
                [p[0] + 0.35, p[1], p[2] * 0.25, p[3], p[4]]
            } else if (r > g + 0.15 && brightness > 0.35) || (b > g + 0.10 && brightness > 0.50) {
                // Bright red/terracotta or bright blue tin roof -> built_up, not water
                [p[0], p[1], p[2] * 0.15, p[3] + 0.40, p[4]]
            } else if r > g && g > b && (r - b) > 0.15 && sat > 0.20 {
                // Warm tan / brown bare soil
                [p[0], p[1] + 0.35, p[2] * 0.20, p[3], p[4]]
            } else {
                p
            };

            let sum: f32 = adjusted.iter().sum::<f32>().max(1e-12);
            adjusted.map(|val| val / sum)
        })
        .collect();

    let refined_slice = refined_pixels.as_slice();
    (0..num_classes)
        .flat_map(|c| {
            (0..hw).map(move |px| {
                if c < 5 {
                    refined_slice[px][c]
                } else {
                    probs[c * hw + px]
                }
            })
        })
        .collect()
}

/// Reference: Geifman and El-Yaniv (2019).
/// Confidence-based selective classification
/// with a reject option for uncertain predictions.
/// https://proceedings.mlr.press/v97/geifman19a.html
/// Convert CHW probabilities into 1-based class IDs (0 = unclassified below `min_confidence`).
pub fn apply_confidence_threshold(
    probs: &[f32],
    num_classes: usize,
    hw: usize,
    min_confidence: f32,
) -> (Vec<u8>, Vec<f32>) {
    (0..hw)
        .map(|px| {
            let (best_c, best_p) = (0..num_classes)
                .map(|c| (c, probs[c * hw + px]))
                .fold((0usize, f32::NEG_INFINITY), |(bc, bp), (c, p)| {
                    if p > bp {
                        (c, p)
                    } else {
                        (bc, bp)
                    }
                });
            let label = if best_p >= min_confidence {
                (best_c + 1) as u8
            } else {
                0
            };
            (label, best_p)
        })
        .unzip()
}

/// Pure 3x3 majority filter to suppress isolated single-pixel classification speckles.
pub fn smooth_label_mask(labels: &[u8], width: usize, height: usize, num_classes: usize) -> Vec<u8> {
    if width < 3 || height < 3 {
        return labels.to_vec();
    }
    (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let idx = y * width + x;
                let center = labels[idx];
                if center == 0 || x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                    return center;
                }
                let neighbors: Vec<u8> = (-1isize..=1)
                    .flat_map(|dy| {
                        (-1isize..=1).map(move |dx| {
                            let ny = (y as isize + dy) as usize;
                            let nx = (x as isize + dx) as usize;
                            labels[ny * width + nx]
                        })
                    })
                    .collect();
                let (best_cls, best_cnt) = (1..=num_classes)
                    .map(|cls| {
                        (
                            cls as u8,
                            neighbors.iter().filter(|&&v| v as usize == cls).count(),
                        )
                    })
                    .max_by_key(|&(_, cnt)| cnt)
                    .unwrap_or((center, 0));

                if best_cnt >= 6 {
                    best_cls
                } else {
                    center
                }
            })
        })
        .collect()
}

/// Pure LUT-based RGBA mask renderer (`H * W * 4`).
pub fn render_rgba_mask(labels: &[u8], classes: &[ClassSpec]) -> Vec<u8> {
    let lut: HashMap<u8, [u8; 4]> = classes
        .iter()
        .filter_map(|c| parse_hex_rgb(&c.color).ok().map(|[r, g, b]| (c.id, [r, g, b, 255])))
        .collect();
    labels
        .iter()
        .flat_map(|id| lut.get(id).copied().unwrap_or([0, 0, 0, 0]))
        .collect()
}
