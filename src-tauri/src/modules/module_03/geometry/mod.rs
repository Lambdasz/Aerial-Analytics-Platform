//! Aggregator and re-export module for the Geometry & Spatial Measurement submodule.
//!
//! Registered submodules:
//! - `geometry_ipc_cmd`: Tauri Command endpoints for distance, area, and perimeter measurements.
//! - `geometry_ipc_struct`: Request/Response DTO structs for geometry measurement IPC.
//! - `geometry_validation_logic`: Pure validation for geographic coordinates and GeoJSON rings.
//! - `geospatial_projection_logic`: Pure coordinate reprojection algorithms (WGS84, EPSG:3857, UTM).
//! - `haversine_distance_logic`: Pure Haversine great-circle distance trigonometric formula.
//! - `spherical_excess_logic`: Pure spherical polygon area and perimeter math formulas.

pub mod geometry_ipc_cmd;
pub mod geometry_ipc_struct;
pub mod geometry_validation_logic;
pub mod geospatial_projection_logic;
pub mod haversine_distance_logic;
pub mod spherical_excess_logic;

pub use geometry_validation_logic::*;
pub use geospatial_projection_logic::*;
pub use haversine_distance_logic::*;
pub use spherical_excess_logic::*;

// Internal compatibility aliases
pub use geometry_ipc_cmd as commands;
pub use spherical_excess_logic as spherical_excess;

#[cfg(test)]
mod tests;
