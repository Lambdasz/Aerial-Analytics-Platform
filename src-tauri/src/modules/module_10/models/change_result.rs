#![allow(dead_code)]

//! Typed tree-count validation models and Module 11 adapter payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::modules::module_10::errors::TreeComparisonError;

const SQUARE_METRES_PER_HECTARE: f64 = 10_000.0;

/// Supported areal tree density units emitted by Module 7 (`tree-detection-counting`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DensityUnit {
    #[serde(rename = "per_ha")]
    PerHa,
    #[serde(rename = "per_m2")]
    PerM2,
}

impl DensityUnit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PerHa => "per_ha",
            Self::PerM2 => "per_m2",
        }
    }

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
    pub image_id: String,
    pub plugin_id: String,
    pub execution_status: String,
    pub model_name: String,
    pub confidence_threshold: f64,
    pub tree_count: u32,
    pub analysis_area_m2: Option<f64>,
    pub tree_density: Option<f64>,
    pub tree_density_unit: Option<DensityUnit>,
}

/// Density comparison across two observations, normalized to a common unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDensityComparison {
    pub before_area_m2: f64,
    pub after_area_m2: f64,
    pub area_differs: bool,
    pub before_density: f64,
    pub after_density: f64,
    pub density_delta: f64,
    pub unit: String,
}

/// Self-describing delta metric with explicit units so Module 11 never confuses `pp` vs `pohon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedMetricDelta {
    pub metric: String,
    pub unit: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub direction: String,
}

/// Prepared typed payload for Module 11 Dashboard & Reporting consumption.
///
/// Kept isolated from Module 11's existing `ComparisonRecord` table until
/// Module 11 confirms its multi-metric dashboard contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Module11TemporalPayload {
    pub integration_status: String,
    pub vegetation_coverage: TypedMetricDelta,
    pub tree_count: Option<TypedMetricDelta>,
    pub tree_density: Option<TreeDensityComparison>,
    pub land_cover_transitions: BTreeMap<String, usize>,
}
