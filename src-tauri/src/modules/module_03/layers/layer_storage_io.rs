//! Layanan persistensi SQLite berbasis Diesel ORM untuk konfigurasi layer peta.

use diesel::dsl::exists;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::layer_orm_struct::LayerRow;
use super::types::LayerState;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::layer;

/// Menyimpan atau memperbarui konfigurasi layer ke database SQLite via Diesel ORM.
pub fn save_layer(
    conn: &mut SqliteConnection,
    state: &LayerState,
) -> Result<(), MapControllerError> {
    let now = chrono::Utc::now().to_rfc3339();
    let is_visible = if state.is_visible { 1 } else { 0 };
    let z_index = state.z_index as i64;

    let row = LayerRow {
        id: state.layer_id.clone(),
        project_id: None,
        session_id: None,
        name: state.layer_name.clone(),
        category: state.category.clone(),
        is_visible,
        opacity: state.opacity,
        z_index,
        source_type: state.source_type.clone(),
        source_id: state.source_id.clone(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    diesel::insert_into(layer::table)
        .values(&row)
        .on_conflict(layer::id)
        .do_update()
        .set((
            layer::name.eq(&state.layer_name),
            layer::category.eq(&state.category),
            layer::is_visible.eq(is_visible),
            layer::opacity.eq(state.opacity),
            layer::z_index.eq(z_index),
            layer::source_type.eq(&state.source_type),
            layer::source_id.eq(&state.source_id),
            layer::updated_at.eq(&now),
        ))
        .execute(conn)?;

    Ok(())
}

/// Memperbarui nama layer berdasarkan ID pada tabel SQLite `layer`.
pub fn update_layer_name(
    conn: &mut SqliteConnection,
    layer_id: &str,
    new_name: &str,
) -> Result<bool, MapControllerError> {
    let now = chrono::Utc::now().to_rfc3339();
    let changes = diesel::update(layer::table.filter(layer::id.eq(layer_id)))
        .set((layer::name.eq(new_name), layer::updated_at.eq(&now)))
        .execute(conn)?;
    Ok(changes > 0)
}

/// Memeriksa apakah definisi layer dengan ID tertentu ada pada tabel SQLite `layer`.
pub fn layer_exists(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<bool, MapControllerError> {
    let found: bool =
        diesel::select(exists(layer::table.filter(layer::id.eq(layer_id)))).get_result(conn)?;
    Ok(found)
}

/// Membaca seluruh definisi layer dari tabel SQLite `layer` terurut berdasarkan `z_index`.
pub fn get_saved_layers(
    conn: &mut SqliteConnection,
) -> Result<Vec<LayerState>, MapControllerError> {
    let rows: Vec<LayerRow> = layer::table
        .order(layer::z_index.asc())
        .select(LayerRow::as_select())
        .load(conn)?;

    Ok(rows.into_iter().map(LayerRow::into_state).collect())
}

/// Menghapus layer berdasarkan ID dari tabel SQLite `layer`.
pub fn delete_saved_layer(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<bool, MapControllerError> {
    let changes = diesel::delete(layer::table.filter(layer::id.eq(layer_id))).execute(conn)?;
    Ok(changes > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::db_io::open_in_memory_orm_db;

    #[test]
    fn test_layer_sqlite_crud() {
        let mut conn = open_in_memory_orm_db();

        let state = LayerState {
            layer_id: "layer_ortho_1".to_string(),
            layer_name: "Balikpapan Ortho".to_string(),
            category: "raster".to_string(),
            is_visible: true,
            opacity: 0.8,
            z_index: 2,
            source_type: Some("raster".to_string()),
            source_id: Some("ortho_001".to_string()),
        };

        save_layer(&mut conn, &state).expect("save layer");

        let layers = get_saved_layers(&mut conn).expect("get layers");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].layer_name, "Balikpapan Ortho");
        assert!(layers[0].is_visible);
        assert_eq!(layers[0].z_index, 2);
        assert!(layer_exists(&mut conn, "layer_ortho_1").expect("exists"));

        let deleted = delete_saved_layer(&mut conn, "layer_ortho_1").expect("delete layer");
        assert!(deleted);
        assert!(get_saved_layers(&mut conn)
            .expect("get layers empty")
            .is_empty());
    }
}
