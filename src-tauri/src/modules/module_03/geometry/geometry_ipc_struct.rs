//! DTO (Data Transfer Object) struct definitions for spatial geometry measurements.
//!
//! Components and data types defined in this file:
//! - `MeasureDistanceRequest`: Two `[longitude, latitude]` coordinate points for distance calculation.
//! - `MeasureDistanceResponse`: Computed distance result in meters.
//! - `MeasureAreaRequest`: GeoJSON polygon payload for area calculation.
//! - `MeasureAreaResponse`: Computed area result in square meters.
//! - `MeasurePerimeterRequest`: GeoJSON polygon payload for perimeter calculation.
//! - `MeasurePerimeterResponse`: Computed perimeter result in meters.

use serde::{Deserialize, Serialize};

use crate::modules::module_03::aoi::aoi_entity_struct::{Coordinate, Polygon};

/// Request payload for measuring the great-circle distance between two points.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasureDistanceRequest {
    /// Starting coordinate point `[longitude, latitude]` in WGS84 decimal degrees.
    pub point_a: Coordinate,
    /// Destination coordinate point `[longitude, latitude]` in WGS84 decimal degrees.
    pub point_b: Coordinate,
}

/// Result of measuring the great-circle distance between two points.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasureDistanceResponse {
    /// Computed distance in meters (`m`).
    pub distance_meters: f64,
}

/// Request payload for measuring the area of a polygon on Earth's curved surface.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasureAreaRequest {
    /// Polygon coordinates in RFC 7946 GeoJSON format (outer ring and optional holes).
    pub polygon: Polygon,
}

/// Result of measuring polygon area.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasureAreaResponse {
    /// Computed area in square meters (`m²`).
    pub area_square_meters: f64,
}

/// Request payload for measuring polygon perimeter length.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasurePerimeterRequest {
    /// Polygon coordinates in RFC 7946 GeoJSON format (outer ring and optional holes).
    pub polygon: Polygon,
}

/// Result of measuring polygon perimeter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MeasurePerimeterResponse {
    /// Total computed perimeter in meters (`m`).
    pub perimeter_meters: f64,
}
