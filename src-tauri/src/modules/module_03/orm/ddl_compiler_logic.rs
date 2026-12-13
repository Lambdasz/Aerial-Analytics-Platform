//! Pure Functions: Kompilator spesifikasi DDL terverifikasi menjadi perintah SQLite.
//!
//! Murni deterministik tanpa I/O, tanpa `let mut`, dan tanpa loop `for`.

use diesel::Column;

use super::ddl_traits::DieselTableName;
use super::ddl_types::{Col, ColumnSpec, IndexSpec, SortOrder, SqlDefault, TableSpec};

/// Mengompilasi satu [`ColumnSpec`] menjadi fragmen definisi kolom SQLite.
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

/// Mengompilasi [`TableSpec`] menjadi perintah `CREATE TABLE IF NOT EXISTS ...`.
pub fn compile_create_table(table: &TableSpec) -> String {
    let body = table
        .columns
        .iter()
        .map(|col| format!("    {}", compile_column_fragment(col)))
        .collect::<Vec<_>>()
        .join(",\n");

    format!("CREATE TABLE IF NOT EXISTS {} (\n{}\n)", table.name, body)
}

/// Mengompilasi [`IndexSpec`] menjadi perintah `CREATE INDEX IF NOT EXISTS ...`.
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

/// Mengompilasi pernyataan aditif `ALTER TABLE <table> ADD COLUMN <col>` secara type-safe.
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
