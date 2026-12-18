//! Domain `struct` and `enum` definitions for Module 03's Type-Safe ORM SQLite DDL Builder.
//!
//! This file holds pure data structures only (no `trait`, no `impl`, no I/O).

use std::marker::PhantomData;

use super::ddl_traits::DieselTableName;

/// Physical SQLite column type mapped from a Diesel type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteType {
    /// `TEXT`.
    Text,
    /// `INTEGER`.
    Integer,
    /// `REAL`.
    Real,
}

/// Referential `ON DELETE` action for SQLite foreign keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDelete {
    /// Delete the referencing rows.
    Cascade,
    /// Set the referencing column to `NULL`.
    SetNull,
}

/// Typed `DEFAULT` value for a SQLite column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SqlDefault {
    /// Integer default.
    Integer(i64),
    /// Real default.
    Real(f64),
    /// Text default.
    Text(&'static str),
}

/// Sort direction for a SQLite index column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    /// Ascending.
    Asc,
    /// Descending.
    Desc,
}

/// Foreign key specification validated against `orm_schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeySpec {
    /// Referenced table.
    pub ref_table: &'static str,
    /// Referenced column.
    pub ref_column: &'static str,
    /// What happens when the referenced row is deleted.
    pub on_delete: OnDelete,
}

/// Statically validated SQLite table column specification.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    /// Column name.
    pub name: &'static str,
    /// Column type.
    pub sql_type: SqliteType,
    /// Whether the column is the primary key.
    pub primary_key: bool,
    /// Whether the column is `NOT NULL`.
    pub not_null: bool,
    /// Default value, if any.
    pub default: Option<SqlDefault>,
    /// Foreign key, if any.
    pub foreign_key: Option<ForeignKeySpec>,
}

/// Complete specification of a single Module 03 SQLite table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    /// Table name.
    pub name: &'static str,
    /// Columns in order.
    pub columns: Vec<ColumnSpec>,
}

/// Component column of an index along with its sort order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexColumnSpec {
    /// Column name.
    pub name: &'static str,
    /// Sort order.
    pub order: SortOrder,
}

/// Complete specification of a single Module 03 SQLite index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSpec {
    /// Index name.
    pub name: &'static str,
    /// Table the index belongs to.
    pub table: &'static str,
    /// Indexed columns in order.
    pub columns: Vec<IndexColumnSpec>,
}

/// Immutable builder for a single column bound to Diesel column type `C`.
pub struct Col<C> {
    pub(super) spec: ColumnSpec,
    pub(super) _column: PhantomData<C>,
}

/// Immutable builder for a single table enforcing that every column belongs to table `T`.
pub struct TableDef<T: DieselTableName> {
    pub(super) columns: Vec<ColumnSpec>,
    pub(super) _table: PhantomData<T>,
}

/// Immutable builder for an index verifying that every indexed column belongs to table `T`.
pub struct IndexDef<T: DieselTableName> {
    pub(super) name: &'static str,
    pub(super) columns: Vec<IndexColumnSpec>,
    pub(super) _table: PhantomData<T>,
}
