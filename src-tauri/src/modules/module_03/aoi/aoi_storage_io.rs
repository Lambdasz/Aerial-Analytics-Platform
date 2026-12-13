//! Layanan persistensi SQLite berbasis Diesel ORM untuk entitas Area of Interest (AOI).

use std::collections::HashSet;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::aoi_entity_struct::AoiFeature;
use super::aoi_orm_struct::AoiRow;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::{aoi, session};
use crate::modules::module_03::session_scope_logic::{
    filter_scoped_entities, resolve_persisted_scope, EntityScopeQuery,
};

/// Memuat himpunan `session.id` berstatus `archived` secara lazy dari SQLite.
fn load_archived_session_ids(
    conn: &mut SqliteConnection,
) -> Result<HashSet<String>, MapControllerError> {
    let rows: Vec<(String, String)> = session::table
        .select((session::id, session::status))
        .load(conn)?;
    Ok(rows
        .into_iter()
        .filter(|(_, status)| status.eq_ignore_ascii_case("archived"))
        .map(|(id, _)| id)
        .collect())
}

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
    let (merged_project_id, merged_session_id) = resolve_persisted_scope(
        feature.properties.project_id.as_deref(),
        feature.properties.session_id.as_deref(),
        prev_project.as_deref(),
        prev_session.as_deref(),
    );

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

/// Mengambil data AOI tersimpan yang sesuai dengan `EntityScopeQuery` (proyek, sesi, & status arsip).
pub fn get_saved_aois_scoped(
    conn: &mut SqliteConnection,
    query: &EntityScopeQuery,
) -> Result<Vec<AoiFeature>, MapControllerError> {
    let rows: Vec<AoiRow> = match query.project_id.as_deref() {
        Some(pid) => aoi::table
            .filter(aoi::project_id.eq(pid))
            .order(aoi::created_at.desc())
            .select(AoiRow::as_select())
            .load(conn)?,
        None => aoi::table
            .order(aoi::created_at.desc())
            .select(AoiRow::as_select())
            .load(conn)?,
    };

    let archived_ids = if query.include_archived {
        HashSet::new()
    } else {
        load_archived_session_ids(conn)?
    };

    let features: Vec<AoiFeature> = rows.into_iter().map(AoiRow::into_feature).collect();
    Ok(filter_scoped_entities(
        features,
        query,
        &archived_ids,
        |feat| {
            (
                feat.properties.project_id.as_deref(),
                feat.properties.session_id.as_deref(),
            )
        },
    ))
}

/// Menghapus AOI berdasarkan ID dari tabel SQLite `aoi`.
pub fn delete_saved_aoi(
    conn: &mut SqliteConnection,
    aoi_id: &str,
) -> Result<bool, MapControllerError> {
    let changes = diesel::delete(aoi::table.filter(aoi::id.eq(aoi_id))).execute(conn)?;
    Ok(changes > 0)
}
