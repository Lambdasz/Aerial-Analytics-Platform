//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk manajemen layer peta.
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `get_saved_layers`: Membaca konfigurasi layer tersimpan di SQLite (terurut `z_index DESC`, tersaring `project_id`).
//! - `upsert_layer_state`: Menyimpan/memperbarui status satu layer (`is_visible`, `opacity`, `z_index`) secara lazy ke SQLite.
//! - `save_layers_order`: Menyimpan urutan tumpuk (`z_index`) seluruh layer dalam satu transaksi ACID.

use super::layer_state_struct::LayerState;
use super::layer_storage_io;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::plugin_manager::error::CommandError;

/// Mengambil konfigurasi layer tersimpan di storage SQLite untuk proyek aktif.
#[tauri::command]
pub fn get_saved_layers(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
) -> Result<Vec<LayerState>, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::get_saved_layers_for_project(conn, project_id.as_deref())
    })
}

/// Menyimpan atau memperbarui satu `LayerState` (`is_visible`, `opacity`, `z_index`) ke SQLite.
#[tauri::command]
pub fn upsert_layer_state(
    store: tauri::State<'_, MapStore>,
    layer: LayerState,
) -> Result<LayerState, CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::upsert_layer_state(conn, layer)
    })
}

/// Menyimpan urutan tumpuk (`z_index`) seluruh layer ke SQLite dalam satu transaksi ACID.
#[tauri::command]
pub fn save_layers_order(
    store: tauri::State<'_, MapStore>,
    layers: Vec<LayerState>,
) -> Result<(), CommandError> {
    ipc_handler::handle_db_command(&store, |conn| {
        layer_storage_io::save_layers_order(conn, layers)
    })
}
