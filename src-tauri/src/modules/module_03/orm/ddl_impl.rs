//! Implementations (`impl`) for Diesel mapping traits and Module 03's immutable SQLite DDL builders.
//!
//! All builder methods are immutable with no `let mut` and no `for` loops.

use std::marker::PhantomData;

use diesel::expression::Expression;
use diesel::sql_types::{BigInt, Double, Integer, Nullable, Text};
use diesel::Column;

use super::ddl_traits::{DieselSqlTypeMapping, DieselTableName};
use super::ddl_types::{
    Col, ColumnSpec, ForeignKeySpec, IndexColumnSpec, IndexDef, IndexSpec, OnDelete, SortOrder,
    SqlDefault, SqliteType, TableDef, TableSpec,
};
use super::orm_schema::{
    annotation, aoi, import_job, layer, ortho_image, project, session, sp_result, sp_result_feature,
};

// ── Enum Formatting Impls ────────────────────────────────────────────────────

impl SqliteType {
    /// SQL keyword for the column type.
    pub const fn as_sql(self) -> &'static str {
        match self {
            Self::Text => "TEXT",
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
        }
    }
}

impl OnDelete {
    /// SQL clause for the delete action.
    pub const fn as_sql(self) -> &'static str {
        match self {
            Self::Cascade => "CASCADE",
            Self::SetNull => "SET NULL",
        }
    }
}

impl SqlDefault {
    /// `DEFAULT` clause for the value.
    pub fn to_sql(self) -> String {
        match self {
            Self::Integer(v) => format!("DEFAULT {v}"),
            Self::Real(v) => format!("DEFAULT {v:?}"),
            Self::Text(v) => format!("DEFAULT '{}'", v.replace('\'', "''")),
        }
    }
}

// ── Trait Impls: DieselTableName ─────────────────────────────────────────────

impl DieselTableName for project::table {
    const TABLE_NAME: &'static str = "project";
}
impl DieselTableName for session::table {
    const TABLE_NAME: &'static str = "session";
}
impl DieselTableName for aoi::table {
    const TABLE_NAME: &'static str = "aoi";
}
impl DieselTableName for annotation::table {
    const TABLE_NAME: &'static str = "annotation";
}
impl DieselTableName for layer::table {
    const TABLE_NAME: &'static str = "layer";
}
impl DieselTableName for sp_result::table {
    const TABLE_NAME: &'static str = "sp_result";
}
impl DieselTableName for sp_result_feature::table {
    const TABLE_NAME: &'static str = "sp_result_feature";
}
impl DieselTableName for ortho_image::table {
    const TABLE_NAME: &'static str = "ortho_image";
}
impl DieselTableName for import_job::table {
    const TABLE_NAME: &'static str = "import_job";
}

// ── Trait Impls: DieselSqlTypeMapping ────────────────────────────────────────

impl DieselSqlTypeMapping for Text {
    const SQLITE_TYPE: SqliteType = SqliteType::Text;
    const NOT_NULL: bool = true;
}
impl DieselSqlTypeMapping for Nullable<Text> {
    const SQLITE_TYPE: SqliteType = SqliteType::Text;
    const NOT_NULL: bool = false;
}
impl DieselSqlTypeMapping for Integer {
    const SQLITE_TYPE: SqliteType = SqliteType::Integer;
    const NOT_NULL: bool = true;
}
impl DieselSqlTypeMapping for Nullable<Integer> {
    const SQLITE_TYPE: SqliteType = SqliteType::Integer;
    const NOT_NULL: bool = false;
}
impl DieselSqlTypeMapping for BigInt {
    const SQLITE_TYPE: SqliteType = SqliteType::Integer;
    const NOT_NULL: bool = true;
}
impl DieselSqlTypeMapping for Nullable<BigInt> {
    const SQLITE_TYPE: SqliteType = SqliteType::Integer;
    const NOT_NULL: bool = false;
}
impl DieselSqlTypeMapping for Double {
    const SQLITE_TYPE: SqliteType = SqliteType::Real;
    const NOT_NULL: bool = true;
}
impl DieselSqlTypeMapping for Nullable<Double> {
    const SQLITE_TYPE: SqliteType = SqliteType::Real;
    const NOT_NULL: bool = false;
}

// ── Immutable Builder Impls ──────────────────────────────────────────────────

impl<C> Col<C>
where
    C: Column + Expression,
    <C as Expression>::SqlType: DieselSqlTypeMapping,
{
    /// Automatically constructs a column definition from `C::NAME` and `C::SqlType` in `orm_schema`.
    pub fn of(_column: C) -> Self {
        Self {
            spec: ColumnSpec {
                name: C::NAME,
                sql_type: <<C as Expression>::SqlType as DieselSqlTypeMapping>::SQLITE_TYPE,
                primary_key: false,
                not_null: <<C as Expression>::SqlType as DieselSqlTypeMapping>::NOT_NULL,
                default: None,
                foreign_key: None,
            },
            _column: PhantomData,
        }
    }
}

impl<C> Col<C> {
    /// Marks the column as `PRIMARY KEY`.
    pub fn primary_key(self) -> Self {
        Self {
            spec: ColumnSpec {
                primary_key: true,
                ..self.spec
            },
            _column: PhantomData,
        }
    }

    /// Sets a typed `DEFAULT` value for this column.
    pub fn default(self, value: SqlDefault) -> Self {
        Self {
            spec: ColumnSpec {
                default: Some(value),
                ..self.spec
            },
            _column: PhantomData,
        }
    }

    /// Adds a verified `REFERENCES <ref_table>(<ref_col>) ON DELETE <action>` relation.
    pub fn references<R>(self, _target: R, on_delete: OnDelete) -> Self
    where
        R: Column,
        <R as Column>::Table: DieselTableName,
    {
        Self {
            spec: ColumnSpec {
                foreign_key: Some(ForeignKeySpec {
                    ref_table: <<R as Column>::Table as DieselTableName>::TABLE_NAME,
                    ref_column: R::NAME,
                    on_delete,
                }),
                ..self.spec
            },
            _column: PhantomData,
        }
    }

    /// Extracts the pure column specification.
    pub fn into_spec(self) -> ColumnSpec {
        self.spec
    }
}

impl<T: DieselTableName> TableDef<T> {
    /// Starts an empty table definition for a Diesel table.
    pub fn new(_table: T) -> Self {
        Self {
            columns: Vec::new(),
            _table: PhantomData,
        }
    }

    /// Immutably appends column `C` belonging to table `T` (mismatched table = compile error).
    pub fn col<C>(self, column: Col<C>) -> Self
    where
        C: Column<Table = T>,
    {
        Self {
            columns: self
                .columns
                .into_iter()
                .chain(std::iter::once(column.into_spec()))
                .collect(),
            _table: PhantomData,
        }
    }

    /// Produces the final [`TableSpec`] for DDL compilation.
    pub fn finish(self) -> TableSpec {
        TableSpec {
            name: T::TABLE_NAME,
            columns: self.columns,
        }
    }
}

impl<T: DieselTableName> IndexDef<T> {
    /// Starts an index definition with the given name on a Diesel table.
    pub fn new(name: &'static str, _table: T) -> Self {
        Self {
            name,
            columns: Vec::new(),
            _table: PhantomData,
        }
    }

    /// Appends an ascending (`ASC`) index column.
    pub fn asc<C>(self, _column: C) -> Self
    where
        C: Column<Table = T>,
    {
        Self {
            name: self.name,
            columns: self
                .columns
                .into_iter()
                .chain(std::iter::once(IndexColumnSpec {
                    name: C::NAME,
                    order: SortOrder::Asc,
                }))
                .collect(),
            _table: PhantomData,
        }
    }

    /// Appends a descending (`DESC`) index column.
    pub fn desc<C>(self, _column: C) -> Self
    where
        C: Column<Table = T>,
    {
        Self {
            name: self.name,
            columns: self
                .columns
                .into_iter()
                .chain(std::iter::once(IndexColumnSpec {
                    name: C::NAME,
                    order: SortOrder::Desc,
                }))
                .collect(),
            _table: PhantomData,
        }
    }

    /// Produces the final [`IndexSpec`] for DDL compilation.
    pub fn finish(self) -> IndexSpec {
        IndexSpec {
            name: self.name,
            table: T::TABLE_NAME,
            columns: self.columns,
        }
    }
}
