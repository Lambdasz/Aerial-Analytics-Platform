//! Pure functional logic for generating spatial feature identifiers (zero I/O).
//!
//! Components and functions defined in this file:
//! - `get_feature_id`: Determines a sanitized feature ID for each `SpatialResult`.

use super::sp_result_struct::{SpatialProperties, SpatialResult};
use crate::modules::module_03::storage_utils::sanitize_filename;

/// Generates a clean unique ID for each spatial feature based on its properties.
pub fn get_feature_id(feature: &SpatialResult, index: usize) -> String {
    match &feature.properties {
        SpatialProperties::Tree(t) => sanitize_filename(&t.tree_id),
        SpatialProperties::InspectionPath(p) => sanitize_filename(&p.path_id),
        SpatialProperties::Generic(map) => {
            if let Some(id) = map.get("plot_id").and_then(|v| v.as_str()) {
                sanitize_filename(id)
            } else if let Some(id) = map.get("tree_id").and_then(|v| v.as_str()) {
                sanitize_filename(id)
            } else if let Some(id) = map.get("path_id").and_then(|v| v.as_str()) {
                sanitize_filename(id)
            } else {
                format!("feat_{:04}", index + 1)
            }
        }
        _ => format!("feat_{:04}", index + 1),
    }
}
