//! Aggregator and re-export module for the Map Annotations submodule.
//!
//! Registered submodules:
//! - `annotation_builder_logic`: Pure functional logic for constructing `AnnotationFeature`.
//! - `annotation_entity_struct`: GeoJSON `AnnotationFeature` data structure definition.
//! - `annotation_ipc_cmd`: Tauri Command endpoints for map inspection annotation CRUD.
//! - `annotation_orm_struct`: Diesel ORM row struct for the SQLite `annotation` table.
//! - `annotation_storage_io`: Diesel ORM SQLite persistence service for annotations.

pub mod annotation_builder_logic;
pub mod annotation_entity_struct;
pub mod annotation_ipc_cmd;
mod annotation_orm_struct;
pub mod annotation_storage_io;

#[cfg(test)]
mod tests;

// Internal backward-compatibility alias
pub use annotation_ipc_cmd as commands;
