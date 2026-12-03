//! Logika fungsional murni untuk menghasilkan pengidentifikasi fitur spasial (zero I/O).
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `get_feature_id`: Menentukan ID fitur yang tersanitasi untuk setiap `SpatialResult`.

use super::sp_result_struct::{SpatialProperties, SpatialResult};
use crate::modules::module_03::storage_utils::sanitize_filename;

/// Menghasilkan ID unik yang bersih untuk setiap fitur spasial berdasarkan propertinya.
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
