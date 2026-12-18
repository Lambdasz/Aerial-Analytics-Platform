#![allow(dead_code)]

//! Cross-module data contracts for temporal change analysis.
//!
//! Provides pure data-construction functions that package temporal
//! change results into the DTOs consumed by Module 3 (spatial
//! visualization) and Module 11 (dashboard).

use serde::Serialize;

/// A spatial result layer in the format Module 3 publishes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpatialResultPayload {
    /// Layer id.
    pub layer_id: String,
    /// Layer name.
    pub layer_name: String,
    /// How the layer is drawn.
    pub display_preference: DisplayPreference,
    /// The features of the layer.
    pub spatial_results: Vec<SpatialResultItem>,
}

/// Display style of a published layer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DisplayPreference {
    /// Geometry kind, for example `polygon`.
    #[serde(rename = "type")]
    pub display_type: String,
    /// Colour (CSS colour), if set.
    pub color: Option<String>,
    /// Marker icon, if set.
    pub icon: Option<String>,
}

/// One feature of a published layer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpatialResultItem {
    /// Where the feature came from.
    pub source: String,
    /// GeoJSON geometry.
    pub geometry: serde_json::Value,
    /// Feature properties.
    pub properties: serde_json::Value,
}

/// Packages spatial change areas for Module 3.4 consumption (Module 10.7 -> Module 3.4). Pure.
pub fn get_change_area_result(
    layer_id: String,
    layer_name: String,
    spatial_results: Vec<SpatialResultItem>,
) -> SpatialResultPayload {
    SpatialResultPayload {
        layer_id,
        layer_name,
        display_preference: DisplayPreference {
            display_type: "polygon".to_string(),
            color: Some("#FF0000".to_string()),
            icon: None,
        },
        spatial_results,
    }
}

/// Temporal change result in the shape the dashboard reads.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemporalChangeResult {
    /// Vegetation coverage change, as JSON.
    pub vegetation_coverage_change: serde_json::Value,
    /// Land-cover transitions, as JSON.
    pub land_cover_transition: serde_json::Value,
    /// Change in tree count.
    pub tree_count_delta: i32,
}

/// Packages temporal change results for Module 11.5 consumption (Module 10.8 -> Module 11.5). Pure.
pub fn get_temporal_change_result(
    vegetation_coverage_change: serde_json::Value,
    land_cover_transition: serde_json::Value,
    tree_count_delta: i32,
) -> TemporalChangeResult {
    TemporalChangeResult {
        vegetation_coverage_change,
        land_cover_transition,
        tree_count_delta,
    }
}
