//! Berkas ini adalah modul agregator dan re-export untuk submodul Area of Interest (AOI).
//!
//! Submodul yang terdaftar:
//! - `aoi_builder_logic`: Logika fungsional murni pembentukan GeoJSON AOI Feature.
//! - `aoi_entity_struct`: Definisi struktur data GeoJSON AOI (Coordinate, Polygon, AoiFeature).
//! - `aoi_ipc_cmd`: Endpoint Tauri Command untuk siklus hidup AOI.
//! - `aoi_ipc_struct`: Struct DTO Request/Response untuk IPC AOI.
//! - `aoi_orm_struct`: Struct baris Diesel ORM untuk tabel SQLite `aoi`.
//! - `aoi_storage_io`: Layanan persistensi SQLite berbasis Diesel ORM untuk AOI.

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

// Alias kompatibilitas mundur internal
pub use aoi_ipc_cmd as commands;
