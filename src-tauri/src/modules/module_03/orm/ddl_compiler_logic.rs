//! Pure Functions: Compiler translating verified DDL specifications into SQLite statements.
//!
//! Purely deterministic with no I/O, no `let mut`, and no `for` loops.

use diesel::Column;

use super::ddl_traits::DieselTableName;
use super::ddl_types::{Col, ColumnSpec, IndexSpec, SortOrder, SqlDefault, TableSpec};

/// Compiles a single [`ColumnSpec`] into a SQLite column definition fragment.
fn compile_column_fragment(col: &ColumnSpec) -> String {
    let parts: Vec<String> = [
        Some(col.name.to_string()),
        Some(col.sql_type.as_sql().to_string()),
        col.primary_key.then(|| "PRIMARY KEY".to_string()),
        (!col.primary_key && col.not_null).then(|| "NOT NULL".to_string()),
        col.default.map(SqlDefault::to_sql),
        col.foreign_key.as_ref().map(|fk| {
            format!(
                "REFERENCES {}({}) ON DELETE {}",
                fk.ref_table,
                fk.ref_column,
                fk.on_delete.as_sql()
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();

    parts.join(" ")
}

/// Compiles a [`TableSpec`] into a `CREATE TABLE IF NOT EXISTS ...` statement.
pub fn compile_create_table(table: &TableSpec) -> String {
    let body = table
        .columns
        .iter()
        .map(|col| format!("    {}", compile_column_fragment(col)))
        .collect::<Vec<_>>()
        .join(",\n");

    format!("CREATE TABLE IF NOT EXISTS {} (\n{}\n)", table.name, body)
}

/// Compiles an [`IndexSpec`] into a `CREATE INDEX IF NOT EXISTS ...` statement.
pub fn compile_create_index(index: &IndexSpec) -> String {
    let cols = index
        .columns
        .iter()
        .map(|col| match col.order {
            SortOrder::Asc => col.name.to_string(),
            SortOrder::Desc => format!("{} DESC", col.name),
        })
        .collect::<Vec<_>>()
        .join(", ");

    format!(
        "CREATE INDEX IF NOT EXISTS {} ON {}({})",
        index.name, index.table, cols
    )
}

/// Compiles an additive `ALTER TABLE <table> ADD COLUMN <col>` statement in a type-safe manner.
pub fn compile_add_column<T, C>(_table: T, column: Col<C>) -> String
where
    T: DieselTableName,
    C: Column<Table = T>,
{
    format!(
        "ALTER TABLE {} ADD COLUMN {}",
        T::TABLE_NAME,
        compile_column_fragment(&column.into_spec())
    )
}
