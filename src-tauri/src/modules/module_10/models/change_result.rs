#![allow(dead_code)]

//! Typed tree-count validation models and Module 11 adapter payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::modules::module_10::errors::TreeComparisonError;

const SQUARE_METRES_PER_HECTARE: f64 = 10_000.0;

/// Supported areal tree density units emitted by Module 7 (`tree-detection-counting`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DensityUnit {
    /// Trees per hectare.
    #[serde(rename = "per_ha")]
    PerHa,
    /// Trees per square metre.
    #[serde(rename = "per_m2")]
    PerM2,
}

impl DensityUnit {
    /// Stable name of the unit: `per_ha` or `per_m2`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PerHa => "per_ha",
            Self::PerM2 => "per_m2",
        }
    }

    /// Parses a stored unit name, accepting the English and Indonesian spellings.
    pub fn parse(raw: &str) -> Result<Self, TreeComparisonError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "per_ha" | "trees/ha" | "pohon/ha" => Ok(Self::PerHa),
            "per_m2" | "trees/m2" | "pohon/m2" => Ok(Self::PerM2),
            other => Err(TreeComparisonError::UnsupportedDensityUnit {
                unit: other.to_string(),
            }),
        }
    }

    /// Converts a density value between `per_ha` and `per_m2`. Pure.
    pub fn convert(value: f64, from: Self, to: Self) -> f64 {
        match (from, to) {
            (Self::PerHa, Self::PerHa) | (Self::PerM2, Self::PerM2) => value,
            (Self::PerM2, Self::PerHa) => value * SQUARE_METRES_PER_HECTARE,
            (Self::PerHa, Self::PerM2) => value / SQUARE_METRES_PER_HECTARE,
        }
    }
}

/// Validated Module 7 (`tree-detection-counting`) metrics extracted from one image run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatedTreeRun {
    /// Id of the analysed image.
    pub image_id: String,
    /// Id of the tree detection plugin.
    pub plugin_id: String,
    /// Stored execution status of the run.
    pub execution_status: String,
    /// Name of the detection model.
    pub model_name: String,
    /// Confidence threshold the run used.
    pub confidence_threshold: f64,
    /// Number of trees detected.
    pub tree_count: u32,
    /// Analysed area in square metres, if reported.
    pub analysis_area_m2: Option<f64>,
    /// Tree density, if reported.
    pub tree_density: Option<f64>,
    /// Unit of the tree density, if reported.
    pub tree_density_unit: Option<DensityUnit>,
}

/// Density comparison across two observations, normalized to a common unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDensityComparison {
    /// Analysed area of the "before" run, in square metres.
    pub before_area_m2: f64,
    /// Analysed area of the "after" run, in square metres.
    pub after_area_m2: f64,
    /// Whether the two analysed areas differ noticeably.
    pub area_differs: bool,
    /// Tree density before.
    pub before_density: f64,
    /// Tree density after.
    pub after_density: f64,
    /// Density after minus density before.
    pub density_delta: f64,
    /// Unit of the densities.
    pub unit: String,
}

/// Self-describing delta metric with explicit units so Module 11 never confuses `pp` vs `pohon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedMetricDelta {
    /// Metric name.
    pub metric: String,
    /// Unit of the metric.
    pub unit: String,
    /// Value before.
    pub before: f64,
    /// Value after.
    pub after: f64,
    /// After minus before.
    pub delta: f64,
    /// `increased`, `decreased` or `unchanged`.
    pub direction: String,
}

/// Prepared typed payload for Module 11 Dashboard & Reporting consumption.
///
/// Kept isolated from Module 11's existing `ComparisonRecord` table until
/// Module 11 confirms its multi-metric dashboard contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Module11TemporalPayload {
    /// Whether the dashboard has adopted this payload yet.
    pub integration_status: String,
    /// Vegetation coverage change.
    pub vegetation_coverage: TypedMetricDelta,
    /// Tree count change, when both runs are available.
    pub tree_count: Option<TypedMetricDelta>,
    /// Tree density change, when both runs report a density.
    pub tree_density: Option<TreeDensityComparison>,
    /// Count of each land-cover class transition.
    pub land_cover_transitions: BTreeMap<String, usize>,
}
