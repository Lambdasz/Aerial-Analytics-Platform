//! Compile-time `trait` contracts binding DDL definitions to `diesel::table!` ([`super::orm_schema`]).
//!
//! This file contains pure `trait` declarations only; all `impl` blocks live in [`super::ddl_impl`].

use super::ddl_types::SqliteType;

/// Binds a `diesel::table!`-generated `table` struct to its official SQLite table name.
pub trait DieselTableName {
    const TABLE_NAME: &'static str;
}

/// Maps a Diesel SQL type (`C::SqlType`) to a `(SqliteType, not_null)` pair at compile time.
pub trait DieselSqlTypeMapping {
    const SQLITE_TYPE: SqliteType;
    const NOT_NULL: bool;
}
