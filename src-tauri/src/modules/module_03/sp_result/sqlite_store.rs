//! Layanan persistensi SQLite berbasis Diesel ORM untuk hasil analitik spasial (Spatial Results).

use std::collections::HashSet;

use chrono::Utc;
use diesel::dsl::count_star;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::sp_result_mapper_logic::{
    apply_spatial_result_update, layer_display_meta, payload_to_feature_rows,
    payload_to_header_row, row_to_summary, rows_to_layer_payload,
};
use super::sp_result_orm_struct::{SpResultFeatureRow, SpResultRow};
use super::types::{
    DeleteSpatialResultSummary, LayerPayload, SpatialResultSummary, UpdateSpatialResultPayload,
};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::layer_orm_struct::LayerRow;
use crate::modules::module_03::orm_schema::{layer, session, sp_result, sp_result_feature};
use crate::modules::module_03::session_scope_logic::{
    filter_scoped_entities, normalize_scope_query, resolve_persisted_scope,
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

/// Menyimpan atau memperbarui satu kesatuan layer Spatial Result dan seluruh fiturnya ke SQLite,
/// sambil mempertahankan kepemilikan `(project_id, session_id)` pada `sp_result` dan `layer`.
pub fn save_spatial_result(
    conn: &mut SqliteConnection,
    payload: &LayerPayload,
) -> Result<(), MapControllerError> {
    payload.validate()?;

    let existing_scope: Option<(Option<String>, Option<String>)> = sp_result::table
        .filter(sp_result::layer_id.eq(&payload.layer_id))
        .select((sp_result::project_id, sp_result::session_id))
        .first(conn)
        .optional()?;
    let (prev_project, prev_session) = existing_scope.unwrap_or((None, None));
    let (merged_project_id, merged_session_id) = resolve_persisted_scope(
        payload.project_id.as_deref(),
        payload.session_id.as_deref(),
        prev_project.as_deref(),
        prev_session.as_deref(),
    );

    let now = Utc::now().to_rfc3339();
    let header_row = payload_to_header_row(
        payload,
        merged_project_id.clone(),
        merged_session_id.clone(),
        &now,
    )?;
    let feature_rows = payload_to_feature_rows(payload)?;
    let (opacity, category) = layer_display_meta(&payload.display_preference);

    let layer_row = LayerRow {
        id: payload.layer_id.clone(),
        project_id: merged_project_id,
        session_id: merged_session_id,
        name: payload.layer_name.clone(),
        category: category.to_string(),
        is_visible: 1,
        opacity,
        z_index: 5,
        source_type: Some("spatial_result".to_string()),
        source_id: Some(payload.layer_id.clone()),
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    conn.transaction::<_, MapControllerError, _>(|tx| {
        diesel::insert_into(sp_result::table)
            .values(&header_row)
            .on_conflict(sp_result::layer_id)
            .do_update()
            .set((
                sp_result::project_id.eq(&header_row.project_id),
                sp_result::session_id.eq(&header_row.session_id),
                sp_result::layer_name.eq(&header_row.layer_name),
                sp_result::display_preference.eq(&header_row.display_preference),
                sp_result::feature_count.eq(header_row.feature_count),
                sp_result::concurrency_token.eq(&header_row.concurrency_token),
                sp_result::extra.eq(&header_row.extra),
                sp_result::updated_at.eq(&header_row.updated_at),
            ))
            .execute(tx)?;

        diesel::insert_into(layer::table)
            .values(&layer_row)
            .on_conflict(layer::id)
            .do_update()
            .set((
                layer::project_id.eq(&layer_row.project_id),
                layer::session_id.eq(&layer_row.session_id),
                layer::name.eq(&layer_row.name),
                layer::category.eq(&layer_row.category),
                layer::updated_at.eq(&layer_row.updated_at),
            ))
            .execute(tx)?;

        diesel::delete(
            sp_result_feature::table.filter(sp_result_feature::layer_id.eq(&payload.layer_id)),
        )
        .execute(tx)?;

        feature_rows.iter().try_for_each(|feat_row| {
            diesel::insert_into(sp_result_feature::table)
                .values(feat_row)
                .execute(tx)
                .map(|_| ())
        })?;

        Ok(())
    })
}

/// Mengambil satu data Spatial Result lengkap berdasarkan layer ID dari database SQLite.
pub fn get_saved_spatial_result(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<LayerPayload, MapControllerError> {
    let header: SpResultRow = sp_result::table
        .filter(sp_result::layer_id.eq(layer_id))
        .select(SpResultRow::as_select())
        .first(conn)
        .optional()?
        .ok_or_else(|| {
            MapControllerError::NotFound(format!("Spatial result '{}' not found", layer_id))
        })?;

    let features: Vec<SpResultFeatureRow> = sp_result_feature::table
        .filter(sp_result_feature::layer_id.eq(layer_id))
        .order(sp_result_feature::feature_index.asc())
        .select(SpResultFeatureRow::as_select())
        .load(conn)?;

    rows_to_layer_payload(header, features)
}

/// Mengambil data Spatial Result milik `project_id` aktif (berbasis proyek, menyembunyikan
/// hasil milik sesi berstatus `archived` kecuali `include_archived == true`).
pub fn get_saved_spatial_results_scoped(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
    include_archived: bool,
) -> Result<Vec<LayerPayload>, MapControllerError> {
    let query = normalize_scope_query(project_id, None, false, include_archived);
    let rows: Vec<(String, Option<String>, Option<String>)> = match query.project_id.as_deref() {
        Some(pid) => sp_result::table
            .filter(sp_result::project_id.eq(pid))
            .order(sp_result::created_at.desc())
            .select((
                sp_result::layer_id,
                sp_result::project_id,
                sp_result::session_id,
            ))
            .load(conn)?,
        None => sp_result::table
            .order(sp_result::created_at.desc())
            .select((
                sp_result::layer_id,
                sp_result::project_id,
                sp_result::session_id,
            ))
            .load(conn)?,
    };

    let archived_ids = if query.include_archived {
        HashSet::new()
    } else {
        load_archived_session_ids(conn)?
    };

    let filtered = filter_scoped_entities(rows, &query, &archived_ids, |(_, pid, sid)| {
        (pid.as_deref(), sid.as_deref())
    });

    Ok(filtered
        .into_iter()
        .filter_map(|(id, _, _)| get_saved_spatial_result(conn, &id).ok())
        .collect())
}

/// Mengambil daftar ringkasan Spatial Result (ringan) ter-scope proyek untuk UI Analysis Results.
pub fn get_saved_spatial_results_summary_scoped(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
    include_archived: bool,
) -> Result<Vec<SpatialResultSummary>, MapControllerError> {
    let query = normalize_scope_query(project_id, None, false, include_archived);
    let rows: Vec<SpResultRow> = match query.project_id.as_deref() {
        Some(pid) => sp_result::table
            .filter(sp_result::project_id.eq(pid))
            .order(sp_result::created_at.desc())
            .select(SpResultRow::as_select())
            .load(conn)?,
        None => sp_result::table
            .order(sp_result::created_at.desc())
            .select(SpResultRow::as_select())
            .load(conn)?,
    };

    let archived_ids = if query.include_archived {
        HashSet::new()
    } else {
        load_archived_session_ids(conn)?
    };

    let scoped_rows = filter_scoped_entities(rows, &query, &archived_ids, |row| {
        (row.project_id.as_deref(), row.session_id.as_deref())
    });

    let edited_layer_ids: HashSet<String> = sp_result_feature::table
        .filter(sp_result_feature::edited_fields.is_not_null())
        .filter(sp_result_feature::edited_fields.ne("[]"))
        .select(sp_result_feature::layer_id)
        .distinct()
        .load::<String>(conn)?
        .into_iter()
        .collect();

    Ok(scoped_rows
        .into_iter()
        .map(|row| {
            let has_edited_features = edited_layer_ids.contains(&row.layer_id);
            row_to_summary(row, has_edited_features)
        })
        .collect())
}

/// Memperbarui field aman Spatial Result (nama layer, display_color, icon, fields, edit fitur) di SQLite.
pub fn update_saved_spatial_result(
    conn: &mut SqliteConnection,
    payload: UpdateSpatialResultPayload,
) -> Result<LayerPayload, MapControllerError> {
    let current = get_saved_spatial_result(conn, &payload.id)?;
    let updated = apply_spatial_result_update(current, payload, Utc::now().to_rfc3339());
    save_spatial_result(conn, &updated)?;
    Ok(updated)
}

/// Menghitung dependensi sebelum penghapusan spatial result di SQLite.
pub fn count_spatial_result_dependents(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<DeleteSpatialResultSummary, MapControllerError> {
    let feature_count: i64 = sp_result_feature::table
        .filter(sp_result_feature::layer_id.eq(layer_id))
        .select(count_star())
        .first(conn)
        .unwrap_or(0);

    let layer_count: i64 = layer::table
        .filter(layer::id.eq(layer_id))
        .select(count_star())
        .first(conn)
        .unwrap_or(0);

    Ok(DeleteSpatialResultSummary {
        id: layer_id.to_string(),
        deleted_from_disk: true,
        layers_removed: layer_count.max(0) as usize,
        feature_count: feature_count.max(0) as usize,
        photos_count: 0,
    })
}

/// Menghapus Spatial Result dari SQLite beserta seluruh fiturnya dan layer terkait.
pub fn delete_saved_spatial_result(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<bool, MapControllerError> {
    conn.transaction::<_, MapControllerError, _>(|tx| {
        diesel::delete(sp_result_feature::table.filter(sp_result_feature::layer_id.eq(layer_id)))
            .execute(tx)?;

        let changes = diesel::delete(sp_result::table.filter(sp_result::layer_id.eq(layer_id)))
            .execute(tx)?;

        let _ = diesel::delete(layer::table.filter(layer::id.eq(layer_id))).execute(tx);
        Ok(changes > 0)
    })
}
