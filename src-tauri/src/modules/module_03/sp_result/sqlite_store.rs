//! Layanan persistensi SQLite berbasis Diesel ORM untuk hasil analitik spasial (Spatial Results).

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
    DeleteSpatialResultSummary, LayerPayload, ManualEditsCheckResult, SpatialResultSummary,
    UpdateSpatialResultPayload,
};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::layer_orm_struct::LayerRow;
use crate::modules::module_03::orm_schema::{layer, sp_result, sp_result_feature};

/// Menyimpan atau memperbarui satu kesatuan layer Spatial Result dan seluruh fiturnya ke SQLite.
pub fn save_spatial_result(
    conn: &mut SqliteConnection,
    payload: &LayerPayload,
) -> Result<(), MapControllerError> {
    payload.validate()?;

    let now = Utc::now().to_rfc3339();
    let header_row = payload_to_header_row(payload, &now)?;
    let feature_rows = payload_to_feature_rows(payload)?;
    let (opacity, category) = layer_display_meta(&payload.display_preference);

    let layer_row = LayerRow {
        id: payload.layer_id.clone(),
        project_id: None,
        session_id: None,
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
                layer::name.eq(&layer_row.name),
                layer::category.eq(&layer_row.category),
                layer::opacity.eq(layer_row.opacity),
                layer::updated_at.eq(&layer_row.updated_at),
            ))
            .execute(tx)?;

        diesel::delete(
            sp_result_feature::table.filter(sp_result_feature::layer_id.eq(&payload.layer_id)),
        )
        .execute(tx)?;

        for feat_row in &feature_rows {
            diesel::insert_into(sp_result_feature::table)
                .values(feat_row)
                .execute(tx)?;
        }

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
            MapControllerError::NotFound(format!("Spatial result '{}' tidak ditemukan", layer_id))
        })?;

    let features: Vec<SpResultFeatureRow> = sp_result_feature::table
        .filter(sp_result_feature::layer_id.eq(layer_id))
        .order(sp_result_feature::feature_index.asc())
        .select(SpResultFeatureRow::as_select())
        .load(conn)?;

    rows_to_layer_payload(header, features)
}

/// Mengambil seluruh data Spatial Result yang tersimpan di SQLite.
pub fn get_saved_spatial_results(
    conn: &mut SqliteConnection,
) -> Result<Vec<LayerPayload>, MapControllerError> {
    let ids: Vec<String> = sp_result::table
        .order(sp_result::created_at.desc())
        .select(sp_result::layer_id)
        .load(conn)?;

    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(item) = get_saved_spatial_result(conn, &id) {
            results.push(item);
        }
    }
    Ok(results)
}

/// Mengambil daftar ringkasan Spatial Result (ringan) untuk visualisasi daftar/kartu UI.
pub fn get_saved_spatial_results_summary(
    conn: &mut SqliteConnection,
) -> Result<Vec<SpatialResultSummary>, MapControllerError> {
    let rows: Vec<SpResultRow> = sp_result::table
        .order(sp_result::created_at.desc())
        .select(SpResultRow::as_select())
        .load(conn)?;

    Ok(rows.into_iter().map(row_to_summary).collect())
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

/// Memeriksa keberadaan edit manual pada layer spasial di SQLite.
pub fn check_spatial_result_manual_edits(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<ManualEditsCheckResult, MapControllerError> {
    let exists_count: i64 = sp_result::table
        .filter(sp_result::layer_id.eq(layer_id))
        .select(count_star())
        .first(conn)
        .unwrap_or(0);

    if exists_count == 0 {
        return Ok(ManualEditsCheckResult {
            layer_id: layer_id.to_string(),
            exists: false,
            has_manual_edits: false,
            edited_features_count: 0,
            custom_fields_count: 0,
        });
    }

    let edited_count: i64 = sp_result_feature::table
        .filter(sp_result_feature::layer_id.eq(layer_id))
        .filter(sp_result_feature::edited_fields.is_not_null())
        .filter(sp_result_feature::edited_fields.ne("[]"))
        .select(count_star())
        .first(conn)
        .unwrap_or(0);

    Ok(ManualEditsCheckResult {
        layer_id: layer_id.to_string(),
        exists: true,
        has_manual_edits: edited_count > 0,
        edited_features_count: edited_count.max(0) as usize,
        custom_fields_count: 0,
    })
}
