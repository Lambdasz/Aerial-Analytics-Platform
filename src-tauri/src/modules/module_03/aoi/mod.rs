//! Aggregator and re-export module for the Area of Interest (AOI) submodule.
//!
//! Registered submodules:
//! - `aoi_builder_logic`: Pure functional logic for constructing GeoJSON AOI Features.
//! - `aoi_entity_struct`: GeoJSON AOI data structure definitions (`Coordinate`, `Polygon`, `AoiFeature`).
//! - `aoi_ipc_cmd`: Tauri Command endpoints for the AOI lifecycle.
//! - `aoi_ipc_struct`: Request/Response DTO structs for AOI IPC.
//! - `aoi_orm_struct`: Diesel ORM row struct for the SQLite `aoi` table.
//! - `aoi_storage_io`: Diesel ORM SQLite persistence service for AOIs.

pub mod aoi_builder_logic;
pub mod aoi_entity_struct;
pub mod aoi_ipc_cmd;
pub mod aoi_ipc_struct;
mod aoi_orm_struct;
pub mod aoi_storage_io;

#[cfg(test)]
mod tests;

pub use aoi_builder_logic::create_aoi;
pub use aoi_entity_struct::*;

// Internal backward-compatibility alias
pub use aoi_ipc_cmd as commands;
