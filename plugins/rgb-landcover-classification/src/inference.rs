//! Thin Imperative Shell wrapper around ONNX Runtime (`ort`) for tiled DeepLabV3+ inference.

use crate::types::{PluginError, PreprocessingSpec};
use std::path::Path;

#[cfg(feature = "onnx")]
#[allow(clippy::too_many_arguments)]
pub fn run_tiled_onnx_inference(
    model_path: &Path,
    rgb: &[u8],
    width: usize,
    height: usize,
    tile_size: usize,
    tile_overlap: usize,
    num_classes: usize,
    prep: &PreprocessingSpec,
) -> Result<(Vec<f32>, usize), PluginError> {
    use crate::tiling::{make_blend_window, normalize_rgb_nchw, softmax_chw, tile_starts};
    use ort::session::Session;
    use ort::value::Tensor;

    if !model_path.is_file() {
        return Err(PluginError::MissingModel(format!(
            "ONNX model not found: {}",
            model_path.display()
        )));
    }

    let env = ort::init()
        .build()
        .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

    let mut session = Session::builder(&env)
        .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?
        .commit_from_file(model_path)
        .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

    let eff_tile = if tile_size == 0 { 512 } else { tile_size };
    let ys = tile_starts(height, eff_tile, tile_overlap);
    let xs = tile_starts(width, eff_tile, tile_overlap);

    let hw = width * height;
    let mut accum = vec![0.0_f32; num_classes * hw];
    let mut weights = vec![0.0_f32; hw];
    let mut tiles_processed = 0usize;

    for &y0 in &ys {
        let th = eff_tile.min(height - y0);
        for &x0 in &xs {
            let tw = eff_tile.min(width - x0);
            let mut tile_rgb = vec![0u8; th * tw * 3];
            for ty in 0..th {
                let src = ((y0 + ty) * width + x0) * 3;
                let dst = ty * tw * 3;
                tile_rgb[dst..dst + tw * 3].copy_from_slice(&rgb[src..src + tw * 3]);
            }

            let input_nchw = normalize_rgb_nchw(&tile_rgb, tw, th, prep);
            let tensor = Tensor::from_array(([1usize, 3, th, tw], input_nchw))
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let outputs = session
                .run(ort::inputs!["rgb_nchw" => tensor])
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let (_, logits) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let tile_probs = softmax_chw(logits, num_classes, th * tw);
            let blend = make_blend_window(th, tw, tile_overlap);

            for (ty, tx) in (0..th).flat_map(|ty| (0..tw).map(move |tx| (ty, tx))) {
                let t_idx = ty * tw + tx;
                let g_idx = (y0 + ty) * width + (x0 + tx);
                let w = blend[t_idx];
                weights[g_idx] += w;
                for (c, tp) in tile_probs.chunks_exact(th * tw).enumerate() {
                    accum[c * hw + g_idx] += tp[t_idx] * w;
                }
            }
            tiles_processed += 1;
        }
    }

    // max(1) keeps `chunks_mut` valid when `hw == 0`, where the loop is a no-op anyway.
    for row in accum.chunks_mut(hw.max(1)) {
        for (a, &w) in row.iter_mut().zip(weights.iter()) {
            *a /= w.max(1e-12);
        }
    }

    Ok((accum, tiles_processed))
}

#[cfg(not(feature = "onnx"))]
#[allow(clippy::too_many_arguments)]
pub fn run_tiled_onnx_inference(
    model_path: &Path,
    _rgb: &[u8],
    _width: usize,
    _height: usize,
    _tile_size: usize,
    _tile_overlap: usize,
    _num_classes: usize,
    _prep: &PreprocessingSpec,
) -> Result<(Vec<f32>, usize), PluginError> {
    if !model_path.is_file() {
        return Err(PluginError::MissingModel(format!(
            "ONNX model not found: {}",
            model_path.display()
        )));
    }
    Err(PluginError::InferenceUnavailable(
        "Binary compiled without `--features onnx`. Rebuild with `cargo build --release --features onnx`.".into(),
    ))
}
