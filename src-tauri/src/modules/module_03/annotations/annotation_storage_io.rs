//! Layanan persistensi SQLite berbasis Diesel ORM untuk entitas catatan anotasi peta.

use std::collections::HashSet;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::annotation_entity_struct::AnnotationFeature;
use super::annotation_orm_struct::AnnotationRow;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::{annotation, session};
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

/// Menyimpan atau memperbarui data anotasi ke tabel SQLite `annotation` via Diesel ORM,
/// sambil mempertahankan kepemilikan `(project_id, session_id)` yang sudah tersimpan saat edit.
pub fn save_annotation(
    conn: &mut SqliteConnection,
    feature: &AnnotationFeature,
) -> Result<(), MapControllerError> {
    let geom_str = ipc_handler::serialize_json(&feature.geometry)?;
    let now = chrono::Utc::now().to_rfc3339();
    let schema_version = feature.schema_version as i32;

    let existing_scope: Option<(Option<String>, Option<String>)> = annotation::table
        .filter(annotation::id.eq(&feature.id))
        .select((annotation::project_id, annotation::session_id))
        .first(conn)
        .optional()?;

    let (prev_project, prev_session) = existing_scope.unwrap_or((None, None));
    let (merged_project_id, merged_session_id) = resolve_persisted_scope(
        feature.project_id.as_deref(),
        feature.session_id.as_deref(),
        prev_project.as_deref(),
        prev_session.as_deref(),
    );

    let row = AnnotationRow {
        id: feature.id.clone(),
        project_id: merged_project_id.clone(),
        session_id: merged_session_id.clone(),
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
            annotation::project_id.eq(merged_project_id),
            annotation::session_id.eq(merged_session_id),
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

/// Mengambil data anotasi tersimpan yang sesuai dengan `EntityScopeQuery` (proyek, sesi, & status arsip).
pub fn get_saved_annotations_scoped(
    conn: &mut SqliteConnection,
    query: &EntityScopeQuery,
) -> Result<Vec<AnnotationFeature>, MapControllerError> {
    let rows: Vec<AnnotationRow> = match query.project_id.as_deref() {
        Some(pid) => annotation::table
            .filter(annotation::project_id.eq(pid))
            .order(annotation::created_at.desc())
            .select(AnnotationRow::as_select())
            .load(conn)?,
        None => annotation::table
            .order(annotation::created_at.desc())
            .select(AnnotationRow::as_select())
            .load(conn)?,
    };

    let archived_ids = if query.include_archived {
        HashSet::new()
    } else {
        load_archived_session_ids(conn)?
    };

    let features: Vec<AnnotationFeature> =
        rows.into_iter().map(AnnotationRow::into_feature).collect();
    Ok(filter_scoped_entities(
        features,
        query,
        &archived_ids,
        |feat| (feat.project_id.as_deref(), feat.session_id.as_deref()),
    ))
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
        .ok_or_else(|| MapControllerError::NotFound(format!("Annotation '{}' not found", id)))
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
