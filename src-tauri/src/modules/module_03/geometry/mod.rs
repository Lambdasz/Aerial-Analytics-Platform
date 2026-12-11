//! Berkas ini adalah modul agregator dan re-export untuk submodul Geometri & Pengukuran Spasial.
//!
//! Submodul yang terdaftar:
//! - `geometry_ipc_cmd`: Endpoint Tauri Command untuk pengukuran jarak, luas, dan perimeter.
//! - `geometry_ipc_struct`: Struct DTO Request/Response untuk IPC pengukuran geometri.
//! - `geometry_validation_logic`: Validasi murni koordinat geografis dan cincin GeoJSON.
//! - `geospatial_projection_logic`: Algoritma murni reproyeksi koordinat (WGS84, EPSG:3857, UTM).
//! - `haversine_distance_logic`: Formula trigonometri murni jarak lingkaran besar Haversine.
//! - `spherical_excess_logic`: Formula matematika murni luas poligon bola dan keliling.

pub mod geometry_ipc_cmd;
pub mod geometry_ipc_struct;
pub mod geometry_validation_logic;
pub mod geospatial_projection_logic;
pub mod haversine_distance_logic;
pub mod spherical_excess_logic;

pub use geometry_ipc_cmd::*;
pub use geometry_ipc_struct::*;
pub use geometry_validation_logic::*;
pub use geospatial_projection_logic::*;
pub use haversine_distance_logic::*;
pub use spherical_excess_logic::*;

// Alias kompatibilitas internal
pub use geometry_ipc_cmd as commands;
pub use spherical_excess_logic as spherical_excess;

#[cfg(test)]
mod tests;
