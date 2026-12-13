//! The DeepForest RetinaNet through ONNX Runtime (`ort`), behind the `onnx`
//! cargo feature, like Module 8. Imperative: it loads a file and runs a
//! session; the tiling around it is the pure [`crate::deepforest`].
//!
//! The graph comes from `training/export_onnx.py`: input `image`
//! (`[1, 3, H, W]`, RGB in 0..1, any size), outputs `boxes` (`[N, 4]`, input
//! pixels) and `scores` (`[N]`). A build without the feature still compiles
//! and runs the `stub` detector; [`Model::load`] then reports what is missing.

use std::path::Path;

use crate::error::{PluginError, Result};
use crate::views::RawRow;

/// The binary was compiled with `--features onnx`.
pub const COMPILED: bool = cfg!(feature = "onnx");

fn inference_error(message: impl std::fmt::Display) -> PluginError {
    PluginError::Inference(message.to_string())
}

/// A loaded detector, ready for [`Model::detect`].
pub struct Model {
    #[cfg(feature = "onnx")]
    session: ort::session::Session,
}

#[cfg(feature = "onnx")]
impl Model {
    pub fn load(path: &Path) -> Result<Self> {
        use ort::session::Session;

        if !path.is_file() {
            return Err(inference_error(format!(
                "ONNX model not found: {}",
                path.display()
            )));
        }
        let env = ort::init().build().map_err(inference_error)?;
        let session = Session::builder(&env)
            .map_err(inference_error)?
            .commit_from_file(path)
            .map_err(|e| inference_error(format!("{}: {e}", path.display())))?;
        Ok(Self { session })
    }

    /// One pass over a `width` x `height` planar RGB image (0..1); boxes as
    /// `[x_min, y_min, x_max, y_max, score]` in its pixels.
    pub fn detect(&mut self, chw: Vec<f32>, width: u32, height: u32) -> Result<Vec<RawRow>> {
        use ort::value::Tensor;

        let shape = [1usize, 3, height as usize, width as usize];
        let input = Tensor::from_array((shape, chw)).map_err(inference_error)?;
        let outputs = self
            .session
            .run(ort::inputs!["image" => input])
            .map_err(inference_error)?;
        let (_, boxes) = outputs["boxes"]
            .try_extract_tensor::<f32>()
            .map_err(inference_error)?;
        let (_, scores) = outputs["scores"]
            .try_extract_tensor::<f32>()
            .map_err(inference_error)?;
        if boxes.len() != scores.len() * 4 {
            return Err(inference_error(format!(
                "model answered {} box values for {} scores",
                boxes.len(),
                scores.len()
            )));
        }
        Ok(boxes
            .chunks_exact(4)
            .zip(scores)
            .map(|(b, &s)| {
                [
                    f64::from(b[0]),
                    f64::from(b[1]),
                    f64::from(b[2]),
                    f64::from(b[3]),
                    f64::from(s),
                ]
            })
            .collect())
    }
}

#[cfg(not(feature = "onnx"))]
impl Model {
    pub fn load(_path: &Path) -> Result<Self> {
        Err(inference_error(NOT_COMPILED))
    }

    pub fn detect(&mut self, _chw: Vec<f32>, _width: u32, _height: u32) -> Result<Vec<RawRow>> {
        Err(inference_error(NOT_COMPILED))
    }
}

/// Why a build without the feature cannot run `deepforest`.
pub const NOT_COMPILED: &str = "the plugin was built without the 'onnx' feature, so the \
     'deepforest' detector cannot run; rebuild with `cargo build --release --features onnx` \
     (npm run plugins:build does this)";
