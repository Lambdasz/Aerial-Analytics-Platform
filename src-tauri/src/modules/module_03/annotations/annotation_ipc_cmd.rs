//! Berkas ini berisi implementasi endpoint Tauri IPC Command untuk catatan anotasi peta.
//!
//! Komponen dan fungsi command yang didefinisikan dalam berkas ini:
//! - `create_annotation_cmd`: Command untuk membuat anotasi baru dan menyimpannya ke SQLite.
//! - `get_saved_annotations`: Command untuk mengambil daftar catatan anotasi ter-scope proyek/sesi dari SQLite.
//! - `update_annotation_cmd`: Command untuk memperbarui teks atau geometri anotasi di SQLite.
//! - `delete_annotation_cmd`: Command untuk menghapus anotasi berdasarkan ID dari SQLite.

use super::annotation_builder_logic;
use super::annotation_entity_struct::AnnotationFeature;
use super::annotation_storage_io;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::session_scope_logic::normalize_scope_query;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;
use crate::plugin_manager::error::CommandError;

/// Membuat annotation baru pada peta dan menyimpannya ke SQLite database.
#[tauri::command]
pub fn create_annotation_cmd(
    store: tauri::State<'_, MapStore>,
    annotation_id: String,
    text: String,
    geometry: SpatialGeometry,
    created_at: String,
    project_id: Option<String>,
    session_id: Option<String>,
) -> Result<AnnotationFeature, CommandError> {
    ipc_handler::handle_db_write_command(&store, |conn| {
        let annotation = annotation_builder_logic::create_annotation(
            annotation_id,
            text,
            geometry,
            created_at,
            project_id,
            session_id,
        )?;
        annotation_storage_io::save_annotation(conn, &annotation).map(|()| annotation)
    })
}

/// Mengambil anotasi tersimpan di SQLite database sesuai filter proyek, sesi, dan status arsip.
#[tauri::command]
pub fn get_saved_annotations(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
    session_id: Option<String>,
    project_level_only: Option<bool>,
    include_archived: Option<bool>,
) -> Result<Vec<AnnotationFeature>, CommandError> {
    let query = normalize_scope_query(
        project_id.as_deref(),
        session_id.as_deref(),
        project_level_only.unwrap_or(false),
        include_archived.unwrap_or(false),
    );
    ipc_handler::handle_db_command(&store, |conn| {
        annotation_storage_io::get_saved_annotations_scoped(conn, &query)
    })
}

/// Memperbarui isi atau geometri anotasi tersimpan di SQLite (mempertahankan scope proyek/sesi asli).
#[tauri::command]
pub fn update_annotation_cmd(
    store: tauri::State<'_, MapStore>,
    annotation: AnnotationFeature,
) -> Result<AnnotationFeature, CommandError> {
    ipc_handler::handle_db_write_command(&store, |conn| {
        let recomputed = annotation_builder_logic::recompute_annotation_metrics(annotation)?;
        annotation_storage_io::update_annotation(conn, &recomputed)?;
        annotation_storage_io::get_annotation_by_id(conn, &recomputed.id)
    })
}

/// Menghapus anotasi dari SQLite berdasarkan ID.
#[tauri::command]
pub fn delete_annotation_cmd(
    store: tauri::State<'_, MapStore>,
    annotation_id: String,
) -> Result<bool, CommandError> {
    ipc_handler::handle_db_write_command(&store, |conn| {
        annotation_storage_io::delete_saved_annotation(conn, &annotation_id)
    })
}
