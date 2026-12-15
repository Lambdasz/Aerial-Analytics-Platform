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

    struct TileOutput {
        y0: usize,
        x0: usize,
        th: usize,
        tw: usize,
        probs: Vec<f32>,
        blend: Vec<f32>,
    }

    let tile_coords: Vec<(usize, usize)> = ys
        .iter()
        .flat_map(|&y0| xs.iter().map(move |&x0| (y0, x0)))
        .collect();

    let tile_outputs: Vec<TileOutput> = tile_coords
        .into_iter()
        .map(|(y0, x0)| {
            let th = eff_tile.min(height - y0);
            let tw = eff_tile.min(width - x0);
            let tile_rgb: Vec<u8> = (0..th)
                .flat_map(|ty| {
                    let src = ((y0 + ty) * width + x0) * 3;
                    rgb[src..src + tw * 3].iter().copied()
                })
                .collect();

            let input_nchw = normalize_rgb_nchw(&tile_rgb, tw, th, prep);
            let tensor = Tensor::from_array(([1usize, 3, th, tw], input_nchw))
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let outputs = session
                .run(ort::inputs!["rgb_nchw" => tensor])
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let (_, logits) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| PluginError::InferenceUnavailable(e.to_string()))?;

            let probs = softmax_chw(logits, num_classes, th * tw);
            let blend = make_blend_window(th, tw, tile_overlap);
            Ok(TileOutput {
                y0,
                x0,
                th,
                tw,
                probs,
                blend,
            })
        })
        .collect::<Result<Vec<_>, PluginError>>()?;

    let tiles_processed = tile_outputs.len();
    let weights: Vec<f32> = (0..height)
        .flat_map(|y| {
            let row_tiles: Vec<&TileOutput> = tile_outputs
                .iter()
                .filter(|t| y >= t.y0 && y < t.y0 + t.th)
                .collect();
            (0..width)
                .map(|x| {
                    row_tiles
                        .iter()
                        .filter(|t| x >= t.x0 && x < t.x0 + t.tw)
                        .map(|t| t.blend[(y - t.y0) * t.tw + (x - t.x0)])
                        .sum::<f32>()
                        .max(1e-12)
                })
                .collect::<Vec<_>>()
        })
        .collect();

    let tile_slice = tile_outputs.as_slice();
    let weights_slice = weights.as_slice();
    let accum: Vec<f32> = (0..num_classes)
        .flat_map(|c| {
            (0..height).flat_map(move |y| {
                let row_tiles: Vec<&TileOutput> = tile_slice
                    .iter()
                    .filter(|t| y >= t.y0 && y < t.y0 + t.th)
                    .collect();
                (0..width)
                    .map(|x| {
                        let weighted_sum: f32 = row_tiles
                            .iter()
                            .filter(|t| x >= t.x0 && x < t.x0 + t.tw)
                            .map(|t| {
                                let t_idx = (y - t.y0) * t.tw + (x - t.x0);
                                t.probs[c * t.th * t.tw + t_idx] * t.blend[t_idx]
                            })
                            .sum();
                        weighted_sum / weights_slice[y * width + x]
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();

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
