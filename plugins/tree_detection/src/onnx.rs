//! The DeepForest RetinaNet through ONNX Runtime (`ort`), behind the `onnx`
//! cargo feature, like Module 8. Imperative: it loads a file and runs a
//! session; the tiling around it is the pure [`crate::deepforest`].
//!
//! Model reference:
//! - `weecology/deepforest-tree` (RetinaNet ResNet-50 FPN, MIT License,
//!   https://huggingface.co/weecology/deepforest-tree)
//! - Weinstein et al. (2020), Methods in Ecology and Evolution 11(12), 1743-1751
//!   (https://doi.org/10.1111/2041-210X.13472)
//! - Gan, Wang, & Iio (2023), Remote Sensing 15(3), 778
//!   (https://doi.org/10.3390/rs15030778)
//!
//! GPU execution providers (CUDA when built with `--features cuda`, DirectML
//! on Windows) are tried when requested (`DevicePreference::Auto` or `Gpu`),
//! with controlled fallback to CPU and an explicit `fallback_reason` so the
//! caller and UI always know which hardware actually executed inference.

use std::path::Path;

use crate::error::{PluginError, Result};
use crate::model::DevicePreference;
use crate::views::RawRow;

/// The binary was compiled with `--features onnx`.
pub const COMPILED: bool = cfg!(feature = "onnx");

/// Whether a GPU execution provider was compiled into this binary.
pub const GPU_COMPILED: bool =
    cfg!(feature = "cuda") || cfg!(all(feature = "directml", target_os = "windows"));

fn inference_error(message: impl std::fmt::Display) -> PluginError {
    PluginError::Inference(message.to_string())
}

/// A loaded detector, ready for [`Model::detect`].
pub struct Model {
    #[cfg(feature = "onnx")]
    session: ort::session::Session,
    device: &'static str,
    fallback_reason: Option<String>,
}

impl Model {
    /// Actual hardware device executing inference (`"cuda"`, `"directml"`, or `"cpu"`).
    pub fn device(&self) -> &'static str {
        self.device
    }

    /// Non-empty when GPU execution was requested/attempted but fell back to CPU.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }
}

#[cfg(feature = "onnx")]
impl Model {
    /// Loads the ONNX model with the requested hardware preference and one retry
    /// on transient initialization failure.
    pub fn load(path: &Path, preference: DevicePreference) -> Result<Self> {
        if !path.is_file() {
            return Err(inference_error(format!(
                "ONNX model not found: {}",
                path.display()
            )));
        }
        Self::load_once(path, preference).or_else(|_| Self::load_once(path, preference))
    }

    fn load_once(path: &Path, preference: DevicePreference) -> Result<Self> {
        let env = ort::init().build().map_err(inference_error)?;
        if preference == DevicePreference::Cpu {
            let session = Self::build_cpu_session(&env, path)?;
            return Ok(Self {
                session,
                device: "cpu",
                fallback_reason: None,
            });
        }

        #[allow(unused_mut)]
        let mut gpu_errors: Vec<String> = Vec::new();

        #[cfg(feature = "cuda")]
        {
            match Self::build_cuda_session(&env, path) {
                Ok(session) => {
                    return Ok(Self {
                        session,
                        device: "cuda",
                        fallback_reason: None,
                    });
                }
                Err(err) => gpu_errors.push(format!("CUDA: {err}")),
            }
        }

        #[cfg(all(feature = "directml", target_os = "windows"))]
        {
            match Self::build_directml_session(&env, path) {
                Ok(session) => {
                    return Ok(Self {
                        session,
                        device: "directml",
                        fallback_reason: None,
                    });
                }
                Err(err) => gpu_errors.push(format!("DirectML: {err}")),
            }
        }

        let session = Self::build_cpu_session(&env, path)?;
        let fallback_reason = if !gpu_errors.is_empty() {
            Some(format!(
                "GPU initialization failed ({}); fell back to CPU",
                gpu_errors.join("; ")
            ))
        } else if preference == DevicePreference::Gpu {
            Some("GPU execution requested, but no GPU execution provider is compiled in; fell back to CPU".to_string())
        } else {
            None
        };

        Ok(Self {
            session,
            device: "cpu",
            fallback_reason,
        })
    }

    fn build_cpu_session(
        env: &ort::environment::Environment,
        path: &Path,
    ) -> Result<ort::session::Session> {
        ort::session::Session::builder(env)
            .map_err(inference_error)?
            .commit_from_file(path)
            .map_err(|e| inference_error(format!("{}: {e}", path.display())))
    }

    #[cfg(feature = "cuda")]
    fn build_cuda_session(
        env: &ort::environment::Environment,
        path: &Path,
    ) -> Result<ort::session::Session> {
        use ort::ep::CUDA;

        ort::session::Session::builder(env)
            .map_err(inference_error)?
            .with_execution_providers([CUDA::default().build().error_on_failure()])
            .map_err(inference_error)?
            .commit_from_file(path)
            .map_err(|e| inference_error(format!("{}: {e}", path.display())))
    }

    #[cfg(all(feature = "directml", target_os = "windows"))]
    fn build_directml_session(
        env: &ort::environment::Environment,
        path: &Path,
    ) -> Result<ort::session::Session> {
        use ort::ep::DirectML;

        ort::session::Session::builder(env)
            .map_err(inference_error)?
            .with_execution_providers([DirectML::default().build().error_on_failure()])
            .map_err(inference_error)?
            .commit_from_file(path)
            .map_err(|e| inference_error(format!("{}: {e}", path.display())))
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
    pub fn load(_path: &Path, _preference: DevicePreference) -> Result<Self> {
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
