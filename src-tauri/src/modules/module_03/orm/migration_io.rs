//! Imperative Shell: Migrasi skema SQLite idempoten dan backfill metrik untuk Modul 03.
//!
//! Seluruh pernyataan DDL dikompilasi secara *type-safe* dari [`super::orm_schema`] melalui
//! [`super::ddl_compiler_logic`] & [`super::table_definitions`], lalu dieksekusi murni di atas
//! koneksi `diesel::SqliteConnection` tanpa raw string DDL dan tanpa loop `for` imperatif.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::Text;
use diesel::sqlite::SqliteConnection;

use super::ddl_compiler_logic::{compile_add_column, compile_create_index, compile_create_table};
use super::ddl_types::Col;
use super::orm_schema::annotation;
use super::table_definitions::{map_index_definitions, map_table_definitions};

#[derive(QueryableByName)]
struct PragmaColumnName {
    #[diesel(sql_type = Text)]
    name: String,
}

// ── Schema Migration ─────────────────────────────────────────────────────────

/// Memastikan kolom `calculated_area_sq_m` dan `calculated_length_m` tersedia pada tabel `annotation`.
fn ensure_annotation_metric_columns(conn: &mut SqliteConnection) -> QueryResult<()> {
    let existing_cols: Vec<String> = diesel::sql_query("PRAGMA table_info(annotation)")
        .load::<PragmaColumnName>(conn)?
        .into_iter()
        .map(|row| row.name)
        .collect();

    [
        (
            annotation::calculated_area_sq_m::NAME,
            compile_add_column(annotation::table, Col::of(annotation::calculated_area_sq_m)),
        ),
        (
            annotation::calculated_length_m::NAME,
            compile_add_column(annotation::table, Col::of(annotation::calculated_length_m)),
        ),
    ]
    .into_iter()
    .filter(|(col_name, _)| !existing_cols.iter().any(|existing| existing == col_name))
    .try_for_each(|(_, alter_sql)| conn.batch_execute(&alter_sql))
}

/// Mengisi ulang kolom metrik geodesik (`calculated_area_sq_m`, `calculated_length_m`)
/// untuk baris anotasi lama di SQLite yang masih bernilai `NULL`.
pub fn backfill_annotation_metrics(conn: &mut SqliteConnection) -> QueryResult<usize> {
    let pending: Vec<(String, String)> = annotation::table
        .select((annotation::id, annotation::geometry))
        .filter(
            annotation::calculated_area_sq_m
                .is_null()
                .and(annotation::calculated_length_m.is_null()),
        )
        .load(conn)?;

    pending
        .into_iter()
        .filter_map(|(id, geom_str)| {
            let geometry = serde_json::from_str::<
                crate::modules::module_03::types::geometry_type::SpatialGeometry,
            >(&geom_str)
            .ok()?;
            let (area, length) =
                crate::modules::module_03::annotations::annotation_builder_logic::compute_annotation_metrics(
                    &geometry,
                )
                .ok()?;
            (area.is_some() || length.is_some()).then_some((id, area, length))
        })
        .try_fold(0usize, |updated, (id, area, length)| {
            diesel::update(annotation::table.filter(annotation::id.eq(&id)))
                .set((
                    annotation::calculated_area_sq_m.eq(area),
                    annotation::calculated_length_m.eq(length),
                ))
                .execute(conn)
                .map(|_| updated + 1)
        })
}

/// Menginisialisasi skema relasional Modul 03 (tabel, kolom aditif, backfill metrik, dan indeks)
/// secara idempoten melalui koneksi Diesel ORM.
pub fn migrate_map_schema(conn: &mut SqliteConnection) -> QueryResult<()> {
    map_table_definitions()
        .iter()
        .map(compile_create_table)
        .try_for_each(|ddl| conn.batch_execute(&ddl))?;

    ensure_annotation_metric_columns(conn)?;
    let _ = backfill_annotation_metrics(conn)?;

    map_index_definitions()
        .iter()
        .map(compile_create_index)
        .try_for_each(|ddl| conn.batch_execute(&ddl))
}
