//! Definisi `struct` dan `enum` domain untuk Type-Safe ORM DDL Builder SQLite Modul 03.
//!
//! Berkas ini hanya menyimpan struktur data murni (tanpa `trait`, tanpa `impl`, tanpa I/O).

use std::marker::PhantomData;

use super::ddl_traits::DieselTableName;

/// Tipe kolom fisik SQLite yang dipetakan dari tipe Diesel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteType {
    Text,
    Integer,
    Real,
}

/// Aksi referensial `ON DELETE` untuk *foreign key* SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDelete {
    Cascade,
    SetNull,
}

/// Nilai `DEFAULT` bertipe untuk kolom SQLite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SqlDefault {
    Integer(i64),
    Real(f64),
    Text(&'static str),
}

/// Arah pengurutan kolom indeks SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

/// Spesifikasi *foreign key* yang sudah tervalidasi terhadap `orm_schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeySpec {
    pub ref_table: &'static str,
    pub ref_column: &'static str,
    pub on_delete: OnDelete,
}

/// Spesifikasi kolom tabel SQLite yang tervalidasi secara statis.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    pub name: &'static str,
    pub sql_type: SqliteType,
    pub primary_key: bool,
    pub not_null: bool,
    pub default: Option<SqlDefault>,
    pub foreign_key: Option<ForeignKeySpec>,
}

/// Spesifikasi lengkap satu tabel SQLite Modul 03.
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    pub name: &'static str,
    pub columns: Vec<ColumnSpec>,
}

/// Kolom penyusun indeks beserta arah urutannya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexColumnSpec {
    pub name: &'static str,
    pub order: SortOrder,
}

/// Spesifikasi lengkap satu indeks SQLite Modul 03.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSpec {
    pub name: &'static str,
    pub table: &'static str,
    pub columns: Vec<IndexColumnSpec>,
}

/// Builder imutabel untuk satu kolom yang terikat ke tipe kolom Diesel `C`.
pub struct Col<C> {
    pub(super) spec: ColumnSpec,
    pub(super) _column: PhantomData<C>,
}

/// Builder imutabel untuk satu tabel yang mengunci setiap kolom harus milik tabel `T`.
pub struct TableDef<T: DieselTableName> {
    pub(super) columns: Vec<ColumnSpec>,
    pub(super) _table: PhantomData<T>,
}

/// Builder imutabel untuk indeks yang memverifikasi setiap kolom indeks milik tabel `T`.
pub struct IndexDef<T: DieselTableName> {
    pub(super) name: &'static str,
    pub(super) columns: Vec<IndexColumnSpec>,
    pub(super) _table: PhantomData<T>,
}
