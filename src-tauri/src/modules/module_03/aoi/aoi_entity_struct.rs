//! GeoJSON-standard Area of Interest (AOI) entity struct definitions.
//!
//! Components and data types defined in this file:
//! - `Coordinate`: Type alias for a geographic coordinate pair `[longitude, latitude]`.
//! - `Polygon`: Type alias for GeoJSON polygon linear rings.
//! - `AoiProperties`: AOI attribute metadata struct (name, type, area in square meters, perimeter).
//! - `AoiGeometry`: GeoJSON polygon geometry struct.
//! - `AoiFeature`: Complete GeoJSON Feature struct representing an AOI.

use serde::{Deserialize, Serialize};

/// A single `[longitude, latitude]` coordinate point (RFC 7946, WGS84).
pub type Coordinate = [f64; 2];

/// Polygon: list of *linear rings*. First ring = outer boundary, remaining rings = holes.
pub type Polygon = Vec<Vec<Coordinate>>;

/// AOI metadata for GeoJSON `properties`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AoiProperties {
    pub aoi_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub name: String,
    #[serde(default, alias = "tpe", alias = "tipe", alias = "type")]
    pub aoi_type: Option<String>,
    pub calculated_area_sq_m: f64,
    pub perimeter_m: f64,
    pub created_at: String,
}

/// The `geometry` section of a GeoJSON Feature.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AoiGeometry {
    pub r#type: String,
    pub coordinates: Polygon,
}

/// Standard AOI ready to be exchanged with Module 2 and Modules 4–10.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AoiFeature {
    pub r#type: String,
    pub properties: AoiProperties,
    pub geometry: AoiGeometry,
}

/// Structured input parameters for constructing an `AoiFeature` entity in `create_aoi`.
#[derive(Debug, Clone, PartialEq)]
pub struct CreateAoiInput {
    pub aoi_id: String,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub name: String,
    pub aoi_type: Option<String>,
    pub polygon: Polygon,
    pub created_at: String,
    pub area_sq_m: f64,
    pub perimeter_m: f64,
}
