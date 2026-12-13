//! Domain `struct` and `enum` definitions for Module 03's Type-Safe ORM SQLite DDL Builder.
//!
//! This file holds pure data structures only (no `trait`, no `impl`, no I/O).

use std::marker::PhantomData;

use super::ddl_traits::DieselTableName;

/// Physical SQLite column type mapped from a Diesel type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteType {
    Text,
    Integer,
    Real,
}

/// Referential `ON DELETE` action for SQLite foreign keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDelete {
    Cascade,
    SetNull,
}

/// Typed `DEFAULT` value for a SQLite column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SqlDefault {
    Integer(i64),
    Real(f64),
    Text(&'static str),
}

/// Sort direction for a SQLite index column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

/// Foreign key specification validated against `orm_schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeySpec {
    pub ref_table: &'static str,
    pub ref_column: &'static str,
    pub on_delete: OnDelete,
}

/// Statically validated SQLite table column specification.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    pub name: &'static str,
    pub sql_type: SqliteType,
    pub primary_key: bool,
    pub not_null: bool,
    pub default: Option<SqlDefault>,
    pub foreign_key: Option<ForeignKeySpec>,
}

/// Complete specification of a single Module 03 SQLite table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    pub name: &'static str,
    pub columns: Vec<ColumnSpec>,
}

/// Component column of an index along with its sort order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexColumnSpec {
    pub name: &'static str,
    pub order: SortOrder,
}

/// Complete specification of a single Module 03 SQLite index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSpec {
    pub name: &'static str,
    pub table: &'static str,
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
