//! Tauri IPC command endpoints for map layer management.
//!
//! Components and command functions defined in this file:
//! - `get_saved_layers`: Reads saved layer configurations from SQLite (ordered by `z_index DESC`, filtered by `project_id`).
//! - `upsert_layer_state`: Lazily saves or updates a single layer's state (`is_visible`, `opacity`, `z_index`) in SQLite.
//! - `save_layers_order`: Saves the stacking order (`z_index`) of all layers in a single ACID transaction.

use super::layer_state_struct::LayerState;
use super::layer_storage_io;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;

/// Fetches saved layer configurations from SQLite storage for the active project.
#[tauri::command]
pub fn get_saved_layers(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
) -> Result<Vec<LayerState>, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::get_saved_layers_for_project(conn, project_id.as_deref())
    })
}

/// Saves or updates a single `LayerState` (`is_visible`, `opacity`, `z_index`) in SQLite.
#[tauri::command]
pub fn upsert_layer_state(
    store: tauri::State<'_, MapStore>,
    layer: LayerState,
) -> Result<LayerState, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::upsert_layer_state(conn, layer)
    })
}

/// Saves the stacking order (`z_index`) of all layers to SQLite in a single ACID transaction.
#[tauri::command]
pub fn save_layers_order(
    store: tauri::State<'_, MapStore>,
    layers: Vec<LayerState>,
) -> Result<(), CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::save_layers_order(conn, layers)
    })
}
