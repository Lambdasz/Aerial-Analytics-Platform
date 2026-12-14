//! Unit tests for the type-safe ORM DDL builder (`schema_ddl_logic`), SQLite schema migrations,
//! and annotation metric backfill (`schema`).

use diesel::prelude::*;
use diesel::sql_types::{Integer, Text};

use crate::modules::module_03::orm::ddl_compiler_logic::{
    compile_add_column, compile_create_index, compile_create_table,
};
use crate::modules::module_03::orm::ddl_types::{Col, IndexDef};
use crate::modules::module_03::orm::migration_io::{
    backfill_annotation_metrics, migrate_map_schema,
};
use crate::modules::module_03::orm::orm_schema::{annotation, ortho_image, sp_result_feature};
use crate::modules::module_03::orm::table_definitions::{
    map_index_definitions, map_table_definitions,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

#[derive(QueryableByName)]
struct PragmaColumnRow {
    #[diesel(sql_type = Text)]
    name: String,
    #[diesel(sql_type = Text)]
    #[diesel(column_name = "type")]
    col_type: String,
    #[diesel(sql_type = Integer)]
    notnull: i32,
    #[diesel(sql_type = Integer)]
    pk: i32,
}

#[derive(QueryableByName)]
struct PragmaIndexRow {
    #[diesel(sql_type = Text)]
    name: String,
}

#[test]
fn test_compile_create_table_produces_exact_constraints_and_foreign_keys() {
    let tables = map_table_definitions();
    let sp_feature = tables
        .iter()
        .find(|t| t.name == "sp_result_feature")
        .expect("sp_result_feature spec exists");
    let ddl = compile_create_table(sp_feature);

    assert!(ddl.starts_with("CREATE TABLE IF NOT EXISTS sp_result_feature ("));
    assert!(ddl.contains("id TEXT PRIMARY KEY"));
    assert!(ddl.contains("layer_id TEXT NOT NULL REFERENCES sp_result(layer_id) ON DELETE CASCADE"));
    assert!(ddl.contains("feature_index INTEGER NOT NULL"));
    assert!(ddl.contains("image_url TEXT,") || ddl.contains("image_url TEXT\n"));
    assert!(ddl.contains("extra TEXT NOT NULL DEFAULT '{}'"));

    let layer_spec = tables
        .iter()
        .find(|t| t.name == "layer")
        .expect("layer spec exists");
    let layer_ddl = compile_create_table(layer_spec);
    assert!(layer_ddl.contains("project_id TEXT REFERENCES project(id) ON DELETE SET NULL"));
    assert!(layer_ddl.contains("is_visible INTEGER NOT NULL DEFAULT 1"));
    assert!(layer_ddl.contains("opacity REAL NOT NULL DEFAULT 1.0"));
}

#[test]
fn test_compile_create_index_and_add_column_support_composite_and_desc() {
    let composite = IndexDef::new("idx_sp_result_feature_layer", sp_result_feature::table)
        .asc(sp_result_feature::layer_id)
        .asc(sp_result_feature::feature_index)
        .finish();
    assert_eq!(
        compile_create_index(&composite),
        "CREATE INDEX IF NOT EXISTS idx_sp_result_feature_layer ON sp_result_feature(layer_id, feature_index)"
    );

    let desc_idx = IndexDef::new("idx_ortho_image_imported_at", ortho_image::table)
        .desc(ortho_image::imported_at)
        .finish();
    assert_eq!(
        compile_create_index(&desc_idx),
        "CREATE INDEX IF NOT EXISTS idx_ortho_image_imported_at ON ortho_image(imported_at DESC)"
    );

    let add_col_sql =
        compile_add_column(annotation::table, Col::of(annotation::calculated_area_sq_m));
    assert_eq!(
        add_col_sql,
        "ALTER TABLE annotation ADD COLUMN calculated_area_sq_m REAL"
    );
}

#[test]
fn test_compiled_schema_matches_sqlite_pragma_for_all_seven_tables() {
    // Technical reason for `let mut`: Diesel queries (`sql_query::load`) require `&mut SqliteConnection`.
    let mut conn = open_in_memory_orm_db();
    let tables = map_table_definitions();
    let indexes = map_index_definitions();

    assert_eq!(tables.len(), 7);
    assert_eq!(indexes.len(), 14);

    tables.iter().for_each(|spec| {
        let pragma_cols: Vec<PragmaColumnRow> =
            diesel::sql_query(format!("PRAGMA table_info({})", spec.name))
                .load(&mut conn)
                .expect("read sqlite pragma table_info");

        assert_eq!(
            pragma_cols.len(),
            spec.columns.len(),
            "Jumlah kolom SQLite tabel '{}' harus sama dengan TableSpec",
            spec.name
        );

        spec.columns
            .iter()
            .zip(pragma_cols.iter())
            .for_each(|(expected, actual)| {
                assert_eq!(actual.name, expected.name);
                assert_eq!(actual.col_type, expected.sql_type.as_sql());
                assert_eq!(actual.pk == 1, expected.primary_key);
                assert_eq!(
                    actual.notnull == 1,
                    !expected.primary_key && expected.not_null,
                    "Nullability kolom '{}.{}' harus cocok",
                    spec.name,
                    expected.name
                );
            });
    });

    let actual_indexes: Vec<String> = tables
        .iter()
        .flat_map(|spec| {
            diesel::sql_query(format!("PRAGMA index_list({})", spec.name))
                .load::<PragmaIndexRow>(&mut conn)
                .expect("read sqlite pragma index_list")
                .into_iter()
                .map(|row| row.name)
        })
        .collect();

    let missing_indexes: Vec<&str> = indexes
        .iter()
        .map(|idx| idx.name)
        .filter(|expected| !actual_indexes.iter().any(|actual| actual == expected))
        .collect();
    assert!(
        missing_indexes.is_empty(),
        "Seluruh 14 indeks Modul 03 harus tercipta; hilang: {missing_indexes:?}"
    );
}

#[test]
fn test_migrate_map_schema_is_idempotent() {
    // Technical reason for `let mut`: Diesel migrations require `&mut SqliteConnection`.
    let mut conn = open_in_memory_orm_db();
    assert!(migrate_map_schema(&mut conn).is_ok());
}

#[test]
fn test_backfill_annotation_metrics_populates_null_rows() {
    // Technical reason for `let mut`: Diesel inserts/queries require `&mut SqliteConnection`.
    let mut conn = open_in_memory_orm_db();

    let line_geom = r#"{"type":"LineString","coordinates":[[116.833,-1.270],[116.835,-1.270]]}"#;
    let poly_geom = r#"{"type":"Polygon","coordinates":[[[116.833,-1.270],[116.834,-1.270],[116.834,-1.271],[116.833,-1.271],[116.833,-1.270]]]}"#;
    let point_geom = r#"{"type":"Point","coordinates":[116.833,-1.270]}"#;

    [
        ("old_line", line_geom),
        ("old_poly", poly_geom),
        ("old_point", point_geom),
    ]
    .into_iter()
    .try_for_each(|(id, geom)| {
        diesel::insert_into(annotation::table)
            .values((
                annotation::id.eq(id),
                annotation::schema_version.eq(1),
                annotation::text.eq("legacy"),
                annotation::geometry.eq(geom),
                annotation::calculated_area_sq_m.eq(None::<f64>),
                annotation::calculated_length_m.eq(None::<f64>),
                annotation::created_at.eq("2026-11-01T00:00:00Z"),
                annotation::updated_at.eq("2026-11-01T00:00:00Z"),
            ))
            .execute(&mut conn)
            .map(|_| ())
    })
    .expect("insert legacy annotations");

    let updated = backfill_annotation_metrics(&mut conn).expect("backfill");
    assert_eq!(updated, 2);

    let (line_area, line_len): (Option<f64>, Option<f64>) = annotation::table
        .filter(annotation::id.eq("old_line"))
        .select((
            annotation::calculated_area_sq_m,
            annotation::calculated_length_m,
        ))
        .first(&mut conn)
        .expect("query line");
    assert_eq!(line_area, None);
    assert!(line_len.expect("line len") > 200.0);

    let (poly_area, poly_len): (Option<f64>, Option<f64>) = annotation::table
        .filter(annotation::id.eq("old_poly"))
        .select((
            annotation::calculated_area_sq_m,
            annotation::calculated_length_m,
        ))
        .first(&mut conn)
        .expect("query poly");
    assert!(poly_area.expect("poly area") > 0.0);
    assert!(poly_len.expect("poly perim") > 0.0);

    let updated_again = backfill_annotation_metrics(&mut conn).expect("re-backfill");
    assert_eq!(updated_again, 0);
}
