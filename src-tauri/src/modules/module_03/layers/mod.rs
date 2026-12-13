//! Berkas ini adalah modul agregator dan re-export untuk submodul Pengelolaan Layer Peta.
//!
//! Submodul yang terdaftar:
//! - `layer_ipc_cmd`: Endpoint Tauri Command untuk pembacaan & persistensi konfigurasi layer.
//! - `layer_orm_struct`: Struct baris Diesel ORM untuk tabel SQLite `layer`.
//! - `layer_state_logic`: Logika murni validasi, clamp opacity, orphan session filter, dan pengurutan layer.
//! - `layer_state_struct`: Definisi struktur data `LayerState`.
//! - `layer_storage_io`: Layanan persistensi SQLite berbasis Diesel ORM untuk konfigurasi layer.

pub mod layer_ipc_cmd;
pub mod layer_orm_struct;
pub mod layer_state_logic;
pub mod layer_state_struct;
pub mod layer_storage_io;

#[cfg(test)]
mod tests;

// Alias kompatibilitas mundur internal
pub use layer_ipc_cmd as commands;
pub use layer_state_struct as types;
pub use layer_storage_io as store;
