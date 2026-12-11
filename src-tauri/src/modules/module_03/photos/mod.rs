//! Berkas ini adalah modul agregator dan re-export untuk submodul Foto Drone & Metadata Geotagged.
//!
//! Submodul yang terdaftar:
//! - `drone_photo_ipc_cmd`: Endpoint Tauri Command untuk query foto drone geotagged.
//! - `drone_photo_orm_struct`: Struct baris Diesel ORM untuk tabel `photo` dan proyeksi `image`.
//! - `drone_photo_storage_io`: Layanan pembacaan SQLite berbasis Diesel ORM untuk foto drone.
//! - `drone_photo_struct`: Definisi struktur data `PhotoMetadata`.

pub mod drone_photo_ipc_cmd;
pub mod drone_photo_orm_struct;
pub mod drone_photo_storage_io;
#[cfg(test)]
mod drone_photo_storage_tests;
pub mod drone_photo_struct;

pub use drone_photo_ipc_cmd::*;
pub use drone_photo_struct::*;

// Alias kompatibilitas mundur internal
pub use drone_photo_ipc_cmd as commands;
