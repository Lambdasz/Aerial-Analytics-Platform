//! Aggregator and re-export module for the Drone Photos & Geotagged Metadata submodule.
//!
//! Registered submodules:
//! - `drone_photo_ipc_cmd`: Tauri command endpoints for querying geotagged drone photos and session summaries.
//! - `drone_photo_orm_struct`: Read-only Diesel ORM row structs for Module 1's `image` and `session` tables.
//! - `drone_photo_storage_io`: Diesel ORM SQLite query service for drone photos and sessions.
//! - `drone_photo_struct`: `PhotoMetadata` data structure definition.
//! - `photo_query_logic`: Pure logic for photo queries and active/archived session aggregation.
//! - `photo_session_struct`: `SessionPhotoSummary` and `ProjectPhotoSessionsSummary` session summary data structures.

pub mod drone_photo_ipc_cmd;
pub mod drone_photo_orm_struct;
pub mod drone_photo_storage_io;
pub mod drone_photo_struct;
pub mod photo_query_logic;
pub mod photo_session_struct;

#[cfg(test)]
mod tests;

pub use drone_photo_ipc_cmd::*;
pub use drone_photo_struct::*;
pub use photo_session_struct::*;

// Internal backwards-compatibility alias
pub use drone_photo_ipc_cmd as commands;
