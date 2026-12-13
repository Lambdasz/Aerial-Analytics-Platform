//! Kontrak `trait` compile-time untuk mengikat definisi DDL ke `diesel::table!` ([`super::orm_schema`]).
//!
//! Berkas ini hanya berisi deklarasi `trait` murni; seluruh blok `impl` berada di [`super::ddl_impl`].

use super::ddl_types::SqliteType;

/// Mengikat struct `table` hasil makro `diesel::table!` ke nama tabel SQLite resminya.
pub trait DieselTableName {
    const TABLE_NAME: &'static str;
}

/// Memetakan tipe SQL Diesel (`C::SqlType`) ke pasangan `(SqliteType, not_null)` saat kompilasi.
pub trait DieselSqlTypeMapping {
    const SQLITE_TYPE: SqliteType;
    const NOT_NULL: bool;
}
