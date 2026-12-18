//! Core geospatial geometry data contracts (RFC 7946 GeoJSON).
//!
//! Components defined in this file:
//! - `SpatialGeometry`: Representation of GeoJSON geometry shapes (Point, Polygon, LineString).

use serde::{Deserialize, Serialize};

/// Supported geometry shapes for spatial results (GeoJSON RFC 7946).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum SpatialGeometry {
    /// A single position.
    Point {
        /// `[longitude, latitude]`.
        coordinates: Vec<f64>,
    },
    /// An area with an outer ring and optional holes.
    Polygon {
        /// Rings of `[longitude, latitude]` positions.
        coordinates: Vec<Vec<Vec<f64>>>,
    },
    /// A line through several positions.
    LineString {
        /// `[longitude, latitude]` positions in order.
        coordinates: Vec<Vec<f64>>,
    },
}
