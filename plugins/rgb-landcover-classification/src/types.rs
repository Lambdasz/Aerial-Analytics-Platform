//! Immutable Algebraic Data Types (ADTs) for the Module 8 Functional Core.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backbone {
    Resnet101,
    Xception,
}

impl Backbone {
    pub fn parse(raw: &str) -> Result<Self, PluginError> {
        match raw {
            "resnet101" => Ok(Self::Resnet101),
            "xception" => Ok(Self::Xception),
            other => Err(PluginError::InvalidParameter(format!(
                "backbone must be 'resnet101' or 'xception', got '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Resnet101 => "resnet101",
            Self::Xception => "xception",
        }
    }

    pub fn default_onnx_path(&self) -> &'static str {
        match self {
            Self::Resnet101 => "models/deeplabv3plus_resnet101.onnx",
            Self::Xception => "models/deeplabv3plus_xception.onnx",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    InvalidParameter(String),
    InvalidGeoReference(String),
    MissingModel(String),
    UnsupportedMimeType(String),
    InferenceUnavailable(String),
    Io(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter(msg) => write!(f, "InvalidParameter: {msg}"),
            Self::InvalidGeoReference(msg) => write!(f, "InvalidGeoReference: {msg}"),
            Self::MissingModel(msg) => write!(f, "MissingModel: {msg}"),
            Self::UnsupportedMimeType(msg) => write!(f, "UnsupportedMimeType: {msg}"),
            Self::InferenceUnavailable(msg) => write!(f, "InferenceUnavailable: {msg}"),
            Self::Io(msg) => write!(f, "Io: {msg}"),
        }
    }
}

impl std::error::Error for PluginError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassSpec {
    pub id: u8,
    pub name: String,
    pub color: String,
}

pub fn default_classes() -> Vec<ClassSpec> {
    vec![
        ClassSpec {
            id: 1,
            name: "vegetation".into(),
            color: "#2E7D32".into(),
        },
        ClassSpec {
            id: 2,
            name: "bare_soil".into(),
            color: "#8D6E63".into(),
        },
        ClassSpec {
            id: 3,
            name: "water".into(),
            color: "#1976D2".into(),
        },
        ClassSpec {
            id: 4,
            name: "built_up".into(),
            color: "#757575".into(),
        },
        ClassSpec {
            id: 5,
            name: "other".into(),
            color: "#BDBDBD".into(),
        },
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedParams {
    pub backbone: Backbone,
    pub weights_path: String,
    pub min_confidence: f32,
    pub gsd_m_per_px: f64,
    pub tile_size: usize,
    pub tile_overlap: usize,
    pub grid_rows: usize,
    pub grid_cols: usize,
    pub spectral_refinement: bool,
    pub classes: Vec<ClassSpec>,
    pub plots_json: String,
    pub image_bounds: Option<[f64; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreprocessingSpec {
    pub scale: f32,
    pub mean: Option<[f32; 3]>,
    pub std: Option<[f32; 3]>,
}

impl Default for PreprocessingSpec {
    fn default() -> Self {
        Self {
            scale: 255.0,
            mean: Some([0.485, 0.456, 0.406]),
            std: Some([0.229, 0.224, 0.225]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleSource {
    ExplicitParameter,
    AppMetadata,
    RasterCrs,
    OpticsMetadata,
    AltitudeHfov,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleConfidence {
    Measured,
    Estimated,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleInfo {
    pub gsd_m_per_px: Option<f64>,
    pub source: ScaleSource,
    pub confidence: ScaleConfidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassStatistics {
    pub id: u8,
    pub name: String,
    pub color: String,
    pub pixels: usize,
    pub percent: f64,
    pub area_m2: Option<f64>,
    pub mean_confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub file_path: String,
    pub format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginResult {
    pub execution_id: String,
    pub status: String,
    pub execution_time_ms: u64,
    pub metrics: BTreeMap<String, serde_json::Value>,
    pub artifacts: BTreeMap<String, ArtifactRef>,
    pub error: Option<String>,
}
