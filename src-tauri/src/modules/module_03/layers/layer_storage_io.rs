//! Diesel ORM SQLite persistence service for map layer configurations.

use std::collections::HashSet;

use diesel::dsl::exists;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::layer_orm_struct::LayerRow;
use super::layer_state_logic::{
    filter_and_sort_layers_for_project_with_archived, sanitize_layer_state,
};
use super::types::LayerState;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{layer, session};
use crate::modules::module_03::ortho_source::ortho_scope_logic::normalize_project_scope;

/// Saves or updates a layer configuration in the SQLite database via Diesel ORM.
pub fn save_layer(
    conn: &mut SqliteConnection,
    state: &LayerState,
) -> Result<(), MapControllerError> {
    let now = chrono::Utc::now().to_rfc3339();
    let is_visible = if state.is_visible { 1 } else { 0 };
    let z_index = state.z_index as i64;
    let project_id = normalize_project_scope(state.project_id.as_deref());
    let session_id = normalize_project_scope(state.session_id.as_deref());

    let row = LayerRow {
        id: state.layer_id.clone(),
        project_id: project_id.clone(),
        session_id: session_id.clone(),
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
            layer::project_id.eq(&project_id),
            layer::session_id.eq(&session_id),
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

/// Validates and lazily upserts a single `LayerState` (`is_visible`, `opacity`, `z_index`)
/// into the SQLite `layer` table.
pub fn upsert_layer_state(
    conn: &mut SqliteConnection,
    state: LayerState,
) -> Result<LayerState, MapControllerError> {
    let sanitized = sanitize_layer_state(state)?;
    save_layer(conn, &sanitized)?;
    Ok(sanitized)
}

/// Saves the stacking order (`z_index`) of all layers in a single ACID transaction.
pub fn save_layers_order(
    conn: &mut SqliteConnection,
    states: Vec<LayerState>,
) -> Result<(), MapControllerError> {
    let sanitized: Vec<LayerState> = states
        .into_iter()
        .map(sanitize_layer_state)
        .collect::<Result<Vec<_>, _>>()?;

    conn.transaction::<_, MapControllerError, _>(|tx| {
        sanitized.iter().try_for_each(|state| save_layer(tx, state))
    })
}

/// Updates a layer's name by ID in the SQLite `layer` table.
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

/// Checks whether a layer definition with the given ID exists in the SQLite `layer` table.
pub fn layer_exists(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<bool, MapControllerError> {
    let found: bool =
        diesel::select(exists(layer::table.filter(layer::id.eq(layer_id)))).get_result(conn)?;
    Ok(found)
}

/// Reads all layer definitions from the SQLite `layer` table ordered by `z_index DESC` (top-first).
pub fn get_saved_layers(
    conn: &mut SqliteConnection,
) -> Result<Vec<LayerState>, MapControllerError> {
    let rows: Vec<LayerRow> = layer::table
        .order((layer::z_index.desc(), layer::id.asc()))
        .select(LayerRow::as_select())
        .load(conn)?;

    Ok(rows.into_iter().map(LayerRow::into_state).collect())
}

/// Reads layer definitions applicable to the active `project_id` (isolating orthomosaic,
/// `spatial_result`, and per-session layers; filtering out deleted sessions and archived `spatial_result` layers).
pub fn get_saved_layers_for_project(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
) -> Result<Vec<LayerState>, MapControllerError> {
    let all_layers = get_saved_layers(conn)?;
    let session_rows: Vec<(String, String)> = session::table
        .select((session::id, session::status))
        .load::<(String, String)>(conn)
        .unwrap_or_default();

    let live_session_ids: HashSet<String> = session_rows.iter().map(|(id, _)| id.clone()).collect();
    let archived_session_ids: HashSet<String> = session_rows
        .into_iter()
        .filter(|(_, status)| status.eq_ignore_ascii_case("archived"))
        .map(|(id, _)| id)
        .collect();

    Ok(filter_and_sort_layers_for_project_with_archived(
        all_layers,
        project_id,
        &live_session_ids,
        &archived_session_ids,
    ))
}

/// Deletes a layer by ID from the SQLite `layer` table.
pub fn delete_saved_layer(
    conn: &mut SqliteConnection,
    layer_id: &str,
) -> Result<bool, MapControllerError> {
    let changes = diesel::delete(layer::table.filter(layer::id.eq(layer_id))).execute(conn)?;
    Ok(changes > 0)
}
