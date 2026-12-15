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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timezone {
    #[serde(rename = "Asia/Makassar")]
    AsiaMakassar,
    #[serde(rename = "Asia/Jakarta")]
    AsiaJakarta,
    #[serde(rename = "Asia/Jayapura")]
    AsiaJayapura,
    #[serde(rename = "UTC")]
    Utc,
}

impl Timezone {
    pub fn parse(raw: &str) -> Result<Self, PluginError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "asia/makassar" | "wita" | "balikpapan" | "utc+8" | "+08:00" => {
                Ok(Self::AsiaMakassar)
            }
            "asia/jakarta" | "wib" | "utc+7" | "+07:00" => Ok(Self::AsiaJakarta),
            "asia/jayapura" | "wit" | "utc+9" | "+09:00" => Ok(Self::AsiaJayapura),
            "utc" | "z" | "utc+0" | "+00:00" => Ok(Self::Utc),
            other => Err(PluginError::InvalidParameter(format!(
                "timezone must be 'Asia/Makassar' (WITA/Balikpapan), 'Asia/Jakarta' (WIB), 'Asia/Jayapura' (WIT), or 'UTC', got '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AsiaMakassar => "Asia/Makassar",
            Self::AsiaJakarta => "Asia/Jakarta",
            Self::AsiaJayapura => "Asia/Jayapura",
            Self::Utc => "UTC",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::AsiaMakassar => "WITA (Balikpapan, UTC+8)",
            Self::AsiaJakarta => "WIB (Jakarta, UTC+7)",
            Self::AsiaJayapura => "WIT (Jayapura, UTC+9)",
            Self::Utc => "UTC (+00:00)",
        }
    }

    pub fn offset_seconds(&self) -> i64 {
        match self {
            Self::AsiaMakassar => 8 * 3_600,
            Self::AsiaJakarta => 7 * 3_600,
            Self::AsiaJayapura => 9 * 3_600,
            Self::Utc => 0,
        }
    }

    pub fn offset_iso(&self) -> &'static str {
        match self {
            Self::AsiaMakassar => "+08:00",
            Self::AsiaJakarta => "+07:00",
            Self::AsiaJayapura => "+09:00",
            Self::Utc => "Z",
        }
    }
}

/// Pure ISO-8601 formatter converting UNIX epoch seconds to the selected [`Timezone`].
pub fn format_unix_timestamp(epoch_secs: u64, tz: Timezone) -> String {
    let shifted = (epoch_secs as i64).saturating_add(tz.offset_seconds());
    let days = shifted.div_euclid(86_400);
    let secs_of_day = shifted.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!(
        "{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}{}",
        tz.offset_iso()
    )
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
    pub timezone: Timezone,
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
