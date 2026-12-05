#![allow(dead_code)]

//! Cross-module data contracts for temporal change analysis.
//!
//! Provides pure data-construction functions that package temporal
//! change results into the DTOs consumed by Module 3 (spatial
//! visualization) and Module 11 (dashboard).

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpatialResultPayload {
    pub layer_id: String,
    pub layer_name: String,
    pub display_preference: DisplayPreference,
    pub spatial_results: Vec<SpatialResultItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DisplayPreference {
    #[serde(rename = "type")]
    pub display_type: String,
    pub color: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpatialResultItem {
    pub source: String,
    pub geometry: serde_json::Value,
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

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemporalChangeResult {
    pub vegetation_coverage_change: serde_json::Value,
    pub land_cover_transition: serde_json::Value,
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
