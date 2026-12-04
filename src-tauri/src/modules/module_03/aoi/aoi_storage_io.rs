//! Layanan persistensi SQLite berbasis Diesel ORM untuk entitas Area of Interest (AOI).

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::aoi_orm_struct::AoiRow;
use super::types::AoiFeature;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::aoi;

/// Menyimpan atau memperbarui entitas AOI ke dalam database SQLite via Diesel ORM.
pub fn save_aoi(
    conn: &mut SqliteConnection,
    feature: &AoiFeature,
) -> Result<(), MapControllerError> {
    crate::modules::module_03::geometry::validate_polygon(&feature.geometry.coordinates)?;
    let calculated_area_sq_m =
        crate::modules::module_03::geometry::calculate_area(&feature.geometry.coordinates);
    let perimeter_m =
        crate::modules::module_03::geometry::calculate_perimeter(&feature.geometry.coordinates);

    let geom_str = ipc_handler::serialize_json(&feature.geometry.coordinates)
        .map_err(|e| MapControllerError::InvalidGeometry(e.to_string()))?;
    let now = chrono::Utc::now().to_rfc3339();

    let existing_scope: Option<(Option<String>, Option<String>)> = aoi::table
        .filter(aoi::id.eq(&feature.properties.aoi_id))
        .select((aoi::project_id, aoi::session_id))
        .first(conn)
        .optional()?;

    let (prev_project, prev_session) = existing_scope.unwrap_or((None, None));
    let merged_project_id = feature.properties.project_id.clone().or(prev_project);
    let merged_session_id = feature.properties.session_id.clone().or(prev_session);

    let row = AoiRow {
        id: feature.properties.aoi_id.clone(),
        project_id: merged_project_id.clone(),
        session_id: merged_session_id.clone(),
        name: feature.properties.name.clone(),
        aoi_type: feature.properties.aoi_type.clone(),
        calculated_area_sq_m,
        perimeter_m,
        geometry: geom_str.clone(),
        created_at: feature.properties.created_at.clone(),
        updated_at: now.clone(),
    };

    diesel::insert_into(aoi::table)
        .values(&row)
        .on_conflict(aoi::id)
        .do_update()
        .set((
            aoi::project_id.eq(merged_project_id),
            aoi::session_id.eq(merged_session_id),
            aoi::name.eq(&feature.properties.name),
            aoi::aoi_type.eq(&feature.properties.aoi_type),
            aoi::calculated_area_sq_m.eq(calculated_area_sq_m),
            aoi::perimeter_m.eq(perimeter_m),
            aoi::geometry.eq(&geom_str),
            aoi::updated_at.eq(&now),
        ))
        .execute(conn)?;

    Ok(())
}

/// Mengambil seluruh data AOI yang tersimpan di SQLite, terurut berdasarkan waktu pembuatan terbaru.
pub fn get_saved_aois(conn: &mut SqliteConnection) -> Result<Vec<AoiFeature>, MapControllerError> {
    let rows: Vec<AoiRow> = aoi::table
        .order(aoi::created_at.desc())
        .select(AoiRow::as_select())
        .load(conn)?;

    Ok(rows.into_iter().map(AoiRow::into_feature).collect())
}

/// Menghapus AOI berdasarkan ID dari tabel SQLite `aoi`.
pub fn delete_saved_aoi(
    conn: &mut SqliteConnection,
    aoi_id: &str,
) -> Result<bool, MapControllerError> {
    let changes = diesel::delete(aoi::table.filter(aoi::id.eq(aoi_id))).execute(conn)?;
    Ok(changes > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::aoi::types::{AoiGeometry, AoiProperties};
    use crate::modules::module_03::db_io::open_in_memory_orm_db;

    #[test]
    fn test_aoi_sqlite_crud() {
        let mut conn = open_in_memory_orm_db();

        let aoi = AoiFeature {
            r#type: "Feature".to_string(),
            properties: AoiProperties {
                aoi_id: "aoi_test_1".to_string(),
                project_id: None,
                session_id: None,
                name: "Kebun Sawit A".to_string(),
                aoi_type: Some("Kelapa Sawit".to_string()),
                calculated_area_sq_m: 1000.0,
                perimeter_m: 120.0,
                created_at: "2026-11-15T12:00:00Z".to_string(),
            },
            geometry: AoiGeometry {
                r#type: "Polygon".to_string(),
                coordinates: vec![vec![
                    [116.85, -1.22],
                    [116.86, -1.22],
                    [116.86, -1.23],
                    [116.85, -1.22],
                ]],
            },
        };

        save_aoi(&mut conn, &aoi).expect("save aoi");

        let aois = get_saved_aois(&mut conn).expect("get aois");
        assert_eq!(aois.len(), 1);
        assert_eq!(aois[0].properties.name, "Kebun Sawit A");
        assert_eq!(aois[0].geometry.coordinates.len(), 1);

        let deleted = delete_saved_aoi(&mut conn, "aoi_test_1").expect("delete aoi");
        assert!(deleted);

        let aois_after = get_saved_aois(&mut conn).expect("get aois after delete");
        assert!(aois_after.is_empty());
    }
}
