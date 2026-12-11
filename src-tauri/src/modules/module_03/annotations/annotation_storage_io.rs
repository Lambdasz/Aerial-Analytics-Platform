//! Layanan persistensi SQLite berbasis Diesel ORM untuk entitas catatan anotasi peta.

use diesel::dsl::count_star;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::annotation_entity_struct::AnnotationFeature;
use super::annotation_orm_struct::AnnotationRow;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::annotation;

/// Menyimpan data anotasi ke tabel SQLite `annotation` via Diesel ORM.
pub fn save_annotation(
    conn: &mut SqliteConnection,
    feature: &AnnotationFeature,
) -> Result<(), MapControllerError> {
    let geom_str = ipc_handler::serialize_json(&feature.geometry)?;
    let now = chrono::Utc::now().to_rfc3339();
    let schema_version = feature.schema_version as i32;

    let row = AnnotationRow {
        id: feature.id.clone(),
        project_id: None,
        session_id: None,
        image_id: feature.image_id.clone(),
        schema_version,
        text: feature.text.clone(),
        geometry: geom_str.clone(),
        calculated_area_sq_m: feature.calculated_area_sq_m,
        calculated_length_m: feature.calculated_length_m,
        created_at: feature.created_at.clone(),
        updated_at: now.clone(),
    };

    diesel::insert_into(annotation::table)
        .values(&row)
        .on_conflict(annotation::id)
        .do_update()
        .set((
            annotation::image_id.eq(&feature.image_id),
            annotation::schema_version.eq(schema_version),
            annotation::text.eq(&feature.text),
            annotation::geometry.eq(&geom_str),
            annotation::calculated_area_sq_m.eq(feature.calculated_area_sq_m),
            annotation::calculated_length_m.eq(feature.calculated_length_m),
            annotation::updated_at.eq(&now),
        ))
        .execute(conn)?;

    Ok(())
}

/// Mengambil seluruh data anotasi dari tabel SQLite `annotation` (terurut waktu terbaru).
pub fn get_saved_annotations(
    conn: &mut SqliteConnection,
) -> Result<Vec<AnnotationFeature>, MapControllerError> {
    let rows: Vec<AnnotationRow> = annotation::table
        .order(annotation::created_at.desc())
        .select(AnnotationRow::as_select())
        .load(conn)?;

    Ok(rows.into_iter().map(AnnotationRow::into_feature).collect())
}

/// Mengambil satu anotasi spesifik berdasarkan ID dari SQLite.
pub fn get_annotation_by_id(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<AnnotationFeature, MapControllerError> {
    let row: Option<AnnotationRow> = annotation::table
        .filter(annotation::id.eq(id))
        .select(AnnotationRow::as_select())
        .first(conn)
        .optional()?;

    row.map(AnnotationRow::into_feature)
        .ok_or_else(|| MapControllerError::NotFound(format!("Anotasi '{}' tidak ditemukan", id)))
}

/// Mengupdate data anotasi yang sudah ada di database SQLite.
pub fn update_annotation(
    conn: &mut SqliteConnection,
    feature: &AnnotationFeature,
) -> Result<(), MapControllerError> {
    let _ = get_annotation_by_id(conn, &feature.id)?;
    save_annotation(conn, feature)
}

/// Menghapus anotasi dari tabel SQLite `annotation` berdasarkan ID.
pub fn delete_saved_annotation(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<bool, MapControllerError> {
    let changes = diesel::delete(annotation::table.filter(annotation::id.eq(id))).execute(conn)?;
    Ok(changes > 0)
}

/// Menghitung jumlah anotasi yang terhubung ke ID citra tertentu di tabel SQLite `annotation`.
pub fn count_annotations_by_image_id(
    conn: &mut SqliteConnection,
    image_id: &str,
) -> Result<usize, MapControllerError> {
    let count: i64 = annotation::table
        .filter(annotation::image_id.eq(image_id))
        .select(count_star())
        .first(conn)?;
    Ok(count.max(0) as usize)
}

/// Menghapus seluruh anotasi yang terhubung ke ID citra tertentu dari tabel SQLite `annotation`.
pub fn delete_annotations_by_image_id(
    conn: &mut SqliteConnection,
    image_id: &str,
) -> Result<usize, MapControllerError> {
    let changes = diesel::delete(annotation::table.filter(annotation::image_id.eq(image_id)))
        .execute(conn)?;
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::tests::open_in_memory_orm_db;
    use crate::modules::module_03::types::geometry_type::SpatialGeometry;

    #[test]
    fn test_annotation_sqlite_crud() {
        let mut conn = open_in_memory_orm_db();

        let anno = AnnotationFeature {
            id: "anno_001".to_string(),
            schema_version: 1,
            text: "Pohon tumbang menutup jalan".to_string(),
            geometry: SpatialGeometry::Point {
                coordinates: vec![116.85, -1.22],
            },
            created_at: "2026-11-15T10:00:00Z".to_string(),
            image_id: None,
            calculated_area_sq_m: None,
            calculated_length_m: None,
        };

        save_annotation(&mut conn, &anno).expect("save");

        let found = get_annotation_by_id(&mut conn, "anno_001").expect("find");
        assert_eq!(found.text, "Pohon tumbang menutup jalan");
        assert_eq!(found.image_id, None);

        let updated = AnnotationFeature {
            text: "Pohon sudah dibersihkan".to_string(),
            ..found
        };
        update_annotation(&mut conn, &updated).expect("update");
        let found_updated = get_annotation_by_id(&mut conn, "anno_001").expect("find updated");
        assert_eq!(found_updated.text, "Pohon sudah dibersihkan");

        let list = get_saved_annotations(&mut conn).expect("list");
        assert_eq!(list.len(), 1);

        let deleted = delete_saved_annotation(&mut conn, "anno_001").expect("delete");
        assert!(deleted);
        assert!(get_annotation_by_id(&mut conn, "anno_001").is_err());
    }
}
