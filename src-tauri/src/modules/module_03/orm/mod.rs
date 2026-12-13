//! Lapisan persistensi SQLite berbasis 100% Diesel ORM untuk Modul 03 (Map Explorer).
//!
//! Seluruh komponen SQLite dipecah secara modular berdasarkan tanggung jawab:
//! - [`orm_schema`]: Definisi `diesel::table!` (*single source of truth* untuk DML & DDL).
//! - [`ddl_types`]: Definisi `struct` dan `enum` domain skema DDL.
//! - [`ddl_traits`]: Kontrak `trait` pemetaan compile-time Diesel → SQLite.
//! - [`ddl_impl`]: Implementasi `trait` dan *immutable builder* (`Col`, `TableDef`, `IndexDef`).
//! - [`ddl_compiler_logic`]: Pure functions kompilasi DDL SQLite (`CREATE TABLE`, `CREATE INDEX`, `ALTER TABLE`).
//! - [`table_definitions`]: Katalog pure definisi 7 tabel & 14 indeks Modul 03.
//! - [`migration_io`]: Imperative shell migrasi idempoten & backfill metrik anotasi.
//! - [`db_io`]: Tauri Managed State [`MapStore`] (*lazy* Diesel `SqliteConnection`).

pub mod db_io;
pub mod ddl_compiler_logic;
pub mod ddl_impl;
pub mod ddl_traits;
pub mod ddl_types;
pub mod migration_io;
pub mod orm_schema;
pub mod table_definitions;

pub use db_io::MapStore;
