//! Sinkronisasi database SQLite berbasis Diesel ORM untuk citra ortomosaik (`ortho_source`).
//!
//! Menangani ringkasan cascade delete, penghapusan transaksional dependensi layer & anotasi,
//! rekonsiliasi folder `map_storage/images/` terhadap tabel `layer`, serta registrasi layer ortho.

use std::fs;
use std::path::Path;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::ortho_metadata_struct::{DeleteOrthoSummary, StoredImageMetadata};
use super::ortho_storage_io::{get_images_dir, validate_ortho_id};
use crate::modules::module_03::annotations::store as anno_store;
use crate::modules::module_03::db_io;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::layers::types::LayerState;

/// Menghitung ringkasan dependensi cascade (layer & anotasi SQLite) menggunakan koneksi Diesel ORM.
pub fn get_ortho_cascade_summary_with_conn(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;

    let layer_exists = layer_store::layer_exists(conn, id)?;
    let anno_count = anno_store::count_annotations_by_image_id(conn, id)?;

    Ok(DeleteOrthoSummary {
        id: id.to_string(),
        image_deleted: false,
        layer_deleted: layer_exists,
        annotations_deleted_count: anno_count,
    })
}

/// Menghitung data cascade (layer dan anotasi terikat pada SQLite) sebelum penghapusan citra.
pub fn get_ortho_cascade_summary(id: &str) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;
    db_io::with_global_db_connection(|conn| get_ortho_cascade_summary_with_conn(conn, id))
}

/// Menghapus dependensi SQLite (layer dan anotasi terikat) dalam satu transaksi Diesel ORM.
pub fn delete_ortho_db_dependents(id: &str) -> Result<(bool, usize), MapControllerError> {
    db_io::with_global_db_connection(|conn| {
        conn.transaction::<_, MapControllerError, _>(|tx| {
            let layer_deleted = layer_store::delete_saved_layer(tx, id)?;
            let anno_count = anno_store::delete_annotations_by_image_id(tx, id)?;
            Ok((layer_deleted, anno_count))
        })
    })
}

/// Menangani sisa folder karantina `.trash_*` terhadap keberadaan row `layer` di SQLite.
fn reconcile_quarantined_folders(conn: &mut SqliteConnection, images_dir: &Path) {
    if !images_dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(images_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(without_prefix) = name.strip_prefix(".trash_") else {
            continue;
        };
        let image_id = match without_prefix.rfind('_') {
            Some(last_under) => &without_prefix[..last_under],
            None => without_prefix,
        };

        let has_layer = layer_store::layer_exists(conn, image_id).unwrap_or(false);
        if has_layer {
            let restored_dir = images_dir.join(image_id);
            if !restored_dir.exists() {
                let _ = fs::rename(&path, &restored_dir);
            } else {
                let _ = fs::remove_dir_all(&path);
            }
        } else {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Auto-heal: mendaftarkan ulang layer raster yang hilang di SQLite dari `meta.json` valid.
fn auto_heal_missing_layers(conn: &mut SqliteConnection, images_dir: &Path) {
    if !images_dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(images_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        if folder_name.starts_with('.') {
            continue;
        }
        let is_ortho = validate_ortho_id(&folder_name).is_ok();
        let is_raster = folder_name.starts_with("raster_");
        if !is_ortho && !is_raster {
            continue;
        }

        if layer_store::layer_exists(conn, &folder_name).unwrap_or(false) {
            continue;
        }
        let meta_file = path.join("meta.json");
        let Ok(content) = fs::read_to_string(&meta_file) else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<StoredImageMetadata>(&content) else {
            continue;
        };
        let layer_state = LayerState {
            layer_id: folder_name.clone(),
            layer_name: meta.filename,
            category: "raster".to_string(),
            is_visible: true,
            opacity: 1.0,
            z_index: 10,
            source_type: Some("raster".to_string()),
            source_id: Some(folder_name),
        };
        let _ = layer_store::save_layer(conn, &layer_state);
    }
}

/// Menghapus row layer raster yatim di SQLite yang foldernya sudah tidak ada di disk.
fn remove_orphan_raster_layers(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<(), MapControllerError> {
    let saved_layers = layer_store::get_saved_layers(conn)?;
    let result_img_dir = images_dir.join("result_image");

    for layer_state in saved_layers {
        let is_ortho = validate_ortho_id(&layer_state.layer_id).is_ok();
        let is_raster = layer_state.layer_id.starts_with("raster_");
        if (!is_ortho && !is_raster) || layer_state.category != "raster" {
            continue;
        }

        if images_dir.join(&layer_state.layer_id).exists() {
            continue;
        }

        let found_in_result = result_img_dir.is_dir()
            && fs::read_dir(&result_img_dir)
                .map(|entries| {
                    entries.flatten().any(|r_entry| {
                        r_entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with(&layer_state.layer_id)
                    })
                })
                .unwrap_or(false);

        if !found_in_result {
            let _ = layer_store::delete_saved_layer(conn, &layer_state.layer_id);
        }
    }

    Ok(())
}

/// Rekonsiliasi konsistensi direktori citra dengan tabel SQLite `layer` pada path `images_dir`.
pub fn reconcile_storage_layers_in_dir(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<(), MapControllerError> {
    reconcile_quarantined_folders(conn, images_dir);
    auto_heal_missing_layers(conn, images_dir);
    remove_orphan_raster_layers(conn, images_dir)
}

/// Merekonsiliasi tabel SQLite `layer` terhadap berkas fisik pada direktori citra aplikasi.
pub fn reconcile_storage_layers_with_conn(
    conn: &mut SqliteConnection,
) -> Result<(), MapControllerError> {
    let images_dir = get_images_dir();
    reconcile_storage_layers_in_dir(conn, &images_dir)
}

/// Merekonsiliasi `map_storage/images` terhadap tabel SQLite `layer` menggunakan koneksi DB global.
pub fn reconcile_storage_layers() -> Result<(), MapControllerError> {
    db_io::with_global_db_connection(reconcile_storage_layers_with_conn)
}

/// Mendaftarkan konfigurasi layer orthomosaic baru ke tabel SQLite `layer`.
pub fn register_ortho_layer(
    image_id: &str,
    layer_name: &str,
) -> Result<LayerState, MapControllerError> {
    validate_ortho_id(image_id)?;

    let layer_state = LayerState {
        layer_id: image_id.to_string(),
        layer_name: layer_name.to_string(),
        category: "raster".to_string(),
        is_visible: true,
        opacity: 1.0,
        z_index: 10,
        source_type: Some("raster".to_string()),
        source_id: Some(image_id.to_string()),
    };

    db_io::with_global_db_connection(|conn| {
        layer_store::save_layer(conn, &layer_state)?;
        Ok(layer_state)
    })
}
