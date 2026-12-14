//! Entity struct definitions for field inspection map annotations.
//!
//! Components and data types defined in this file:
//! - `AnnotationFeature`: GeoJSON annotation feature struct (ID, schema version, finding text, spatial geometry).

use crate::modules::module_03::types::geometry_type::SpatialGeometry;
use serde::{Deserialize, Serialize};

/// Returns the default schema version (1) for serialized annotations.
fn default_schema_version() -> u32 {
    1
}

/// Representation of a field inspection annotation on the map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnnotationFeature {
    #[serde(alias = "annotation_id")]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub text: String,
    pub geometry: SpatialGeometry,
    pub created_at: String,
    /// Authoritative backend-computed geodesic area (m²), populated for Polygon geometries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_area_sq_m: Option<f64>,
    /// Backend-computed geodesic length or perimeter (m), populated for LineString/Polygon geometries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_length_m: Option<f64>,
}
