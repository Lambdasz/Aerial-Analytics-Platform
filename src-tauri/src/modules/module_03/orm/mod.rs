//! 100% Diesel ORM-based SQLite persistence layer for Module 03 (Map Explorer).
//!
//! All SQLite components are modularized by responsibility:
//! - [`orm_schema`]: `diesel::table!` definitions (*single source of truth* for DML & DDL).
//! - [`ddl_types`]: DDL schema domain `struct` and `enum` definitions.
//! - [`ddl_traits`]: Compile-time Diesel → SQLite mapping `trait` contracts.
//! - [`ddl_impl`]: `trait` implementations and *immutable builders* (`Col`, `TableDef`, `IndexDef`).
//! - [`ddl_compiler_logic`]: Pure functions for compiling SQLite DDL (`CREATE TABLE`, `CREATE INDEX`, `ALTER TABLE`).
//! - [`table_definitions`]: Pure catalog defining Module 03's 7 tables & 14 indexes.
//! - [`migration_io`]: Imperative shell for idempotent migrations & annotation metric backfill.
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
