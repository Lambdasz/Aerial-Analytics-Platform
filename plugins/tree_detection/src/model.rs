//! Domain types shared by every feature. Plain immutable values: functions
//! take them by reference or by value and return new ones.

use serde::{Deserialize, Serialize};

/// Crown box in image pixel coordinates (x right, y down).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BBox {
    pub x_min: f64,
    pub y_min: f64,
    pub x_max: f64,
    pub y_max: f64,
}

impl BBox {
    pub fn center(&self) -> (f64, f64) {
        (
            (self.x_min + self.x_max) / 2.0,
            (self.y_min + self.y_max) / 2.0,
        )
    }

    pub fn width(&self) -> f64 {
        self.x_max - self.x_min
    }

    pub fn height(&self) -> f64 {
        self.y_max - self.y_min
    }

    pub fn area_px(&self) -> f64 {
        self.width() * self.height()
    }
}

/// A box with the model's confidence, before it gets an id.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoredBox {
    pub bbox: BBox,
    pub confidence: f64,
}

/// WGS84 position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GeoCoordinate {
    pub latitude: f64,
    pub longitude: f64,
}

/// One detected tree in pixel space.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detection {
    pub detection_id: String,
    pub bbox: BBox,
    pub confidence: f64,
}

/// A detection placed on the map: crown center in WGS84 and crown box area.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocatedTree {
    #[serde(flatten)]
    pub detection: Detection,
    pub center: GeoCoordinate,
    pub area_m2: f64,
}

/// What turns pixel positions into WGS84 for a nadir photo centered on `center`.
/// `rotation_deg` is the clockwise angle from north to the image's top edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageGeoreference {
    pub center: GeoCoordinate,
    pub gsd_m: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DensityUnit {
    #[default]
    PerHa,
    PerM2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detector {
    /// Pre-trained RetinaNet tree-crown model, run through ONNX Runtime.
    #[default]
    #[serde(rename = "deepforest")]
    DeepForest,
    /// Returns no detections; for pipeline checks without the model.
    Stub,
}

impl Detector {
    pub const ALL: [Detector; 2] = [Detector::DeepForest, Detector::Stub];

    pub fn name(self) -> &'static str {
        match self {
            Self::DeepForest => "deepforest",
            Self::Stub => "stub",
        }
    }
}

/// Requested execution hardware for ONNX inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevicePreference {
    /// Use GPU acceleration (CUDA/DirectML) when available, else CPU.
    #[default]
    Auto,
    /// Prefer GPU acceleration and emit an explicit warning if falling back to CPU.
    Gpu,
    /// Force CPU execution.
    Cpu,
}
