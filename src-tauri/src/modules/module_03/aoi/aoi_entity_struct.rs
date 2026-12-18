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
    /// Id of the area of interest.
    pub aoi_id: String,
    /// Owning project id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Owning flight session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Name of the area.
    pub name: String,
    /// Optional user-chosen category of the area.
    #[serde(default, alias = "tpe", alias = "tipe", alias = "type")]
    pub aoi_type: Option<String>,
    /// Geodesic area in square metres.
    pub calculated_area_sq_m: f64,
    /// Geodesic perimeter in metres.
    pub perimeter_m: f64,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

/// The `geometry` section of a GeoJSON Feature.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AoiGeometry {
    /// GeoJSON geometry type; always `Polygon`.
    pub r#type: String,
    /// Rings of the polygon as `[longitude, latitude]` pairs.
    pub coordinates: Polygon,
}

/// Standard AOI ready to be exchanged with Module 2 and Modules 4–10.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AoiFeature {
    /// GeoJSON object type; always `Feature`.
    pub r#type: String,
    /// Properties of the area.
    pub properties: AoiProperties,
    /// Outline of the area.
    pub geometry: AoiGeometry,
}

/// Structured input parameters for constructing an `AoiFeature` entity in `create_aoi`.
#[derive(Debug, Clone, PartialEq)]
pub struct CreateAoiInput {
    /// Id of the area of interest.
    pub aoi_id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Name of the area.
    pub name: String,
    /// Optional user-chosen category of the area.
    pub aoi_type: Option<String>,
    /// Outline of the area.
    pub polygon: Polygon,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Area in square metres.
    pub area_sq_m: f64,
    /// Geodesic perimeter in metres.
    pub perimeter_m: f64,
}
