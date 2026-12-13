//! Berkas ini adalah modul agregator dan re-export untuk submodul Foto Drone & Metadata Geotagged.
//!
//! Submodul yang terdaftar:
//! - `drone_photo_ipc_cmd`: Endpoint Tauri Command untuk query foto drone geotagged & ringkasan sesi.
//! - `drone_photo_orm_struct`: Struct baris Diesel ORM baca-saja untuk tabel `image` & `session` Modul 1.
//! - `drone_photo_storage_io`: Layanan pembacaan SQLite berbasis Diesel ORM untuk foto drone & sesi.
//! - `drone_photo_struct`: Definisi struktur data `PhotoMetadata`.
//! - `photo_query_logic`: Pure logic query foto & agregasi sesi aktif/archived.
//! - `photo_session_struct`: Struktur data ringkasan sesi `SessionPhotoSummary` & `ProjectPhotoSessionsSummary`.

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

// Alias kompatibilitas mundur internal
pub use drone_photo_ipc_cmd as commands;
