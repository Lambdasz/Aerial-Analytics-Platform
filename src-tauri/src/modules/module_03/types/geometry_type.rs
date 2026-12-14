//! Core geospatial geometry data contracts (RFC 7946 GeoJSON).
//!
//! Components defined in this file:
//! - `SpatialGeometry`: Representation of GeoJSON geometry shapes (Point, Polygon, LineString).

use serde::{Deserialize, Serialize};

/// Supported geometry shapes for spatial results (GeoJSON RFC 7946).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum SpatialGeometry {
    Point { coordinates: Vec<f64> },
    Polygon { coordinates: Vec<Vec<Vec<f64>>> },
    LineString { coordinates: Vec<Vec<f64>> },
}
