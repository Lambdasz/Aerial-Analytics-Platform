//! Berkas ini adalah modul agregator dan re-export untuk submodul Catatan Anotasi Peta.
//!
//! Submodul yang terdaftar:
//! - `annotation_builder_logic`: Logika fungsional murni pembentukan AnnotationFeature.
//! - `annotation_entity_struct`: Definisi struktur data GeoJSON AnnotationFeature.
//! - `annotation_ipc_cmd`: Endpoint Tauri Command untuk CRUD anotasi inspeksi peta.
//! - `annotation_orm_struct`: Struct baris Diesel ORM untuk tabel SQLite `annotation`.
//! - `annotation_storage_io`: Layanan persistensi SQLite berbasis Diesel ORM untuk anotasi.

pub mod annotation_builder_logic;
pub mod annotation_entity_struct;
pub mod annotation_ipc_cmd;
pub mod annotation_orm_struct;
pub mod annotation_storage_io;

#[cfg(test)]
mod tests;

pub use annotation_builder_logic::*;
pub use annotation_entity_struct::*;
pub use annotation_ipc_cmd::*;

// Alias kompatibilitas mundur internal
pub use annotation_ipc_cmd as commands;
pub use annotation_storage_io as store;
