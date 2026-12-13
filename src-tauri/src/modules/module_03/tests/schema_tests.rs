//! Unit tests untuk migrasi skema SQLite dan backfill metrik anotasi (`schema`).

use diesel::prelude::*;

use crate::modules::module_03::orm_schema::annotation;
use crate::modules::module_03::schema::{backfill_annotation_metrics, migrate_map_schema};
use crate::modules::module_03::tests::open_in_memory_orm_db;

#[test]
fn test_migrate_map_schema_is_idempotent() {
    let mut conn = open_in_memory_orm_db();
    assert!(migrate_map_schema(&mut conn).is_ok());
}

#[test]
fn test_backfill_annotation_metrics_populates_null_rows() {
    let mut conn = open_in_memory_orm_db();

    let line_geom = r#"{"type":"LineString","coordinates":[[116.833,-1.270],[116.835,-1.270]]}"#;
    let poly_geom = r#"{"type":"Polygon","coordinates":[[[116.833,-1.270],[116.834,-1.270],[116.834,-1.271],[116.833,-1.271],[116.833,-1.270]]]}"#;
    let point_geom = r#"{"type":"Point","coordinates":[116.833,-1.270]}"#;

    for (id, geom) in [
        ("old_line", line_geom),
        ("old_poly", poly_geom),
        ("old_point", point_geom),
    ] {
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
            .expect("insert legacy annotation");
    }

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
