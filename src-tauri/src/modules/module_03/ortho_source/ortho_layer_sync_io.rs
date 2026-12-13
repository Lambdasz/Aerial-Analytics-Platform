//! Sinkronisasi database SQLite berbasis Diesel ORM untuk citra ortomosaik (`ortho_source`).
//!
//! Menangani ringkasan cascade delete, penghapusan transaksional dependensi (`ortho_image`
//! dan `layer`), migrasi satu-kali berkas JSON legacy di disk ke SQLite,
//! rekonsiliasi folder `map_storage/images/` terhadap tabel SQLite, serta registrasi layer ortho.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use diesel::dsl::exists;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::ortho_metadata_struct::{DeleteOrthoSummary, StoredImageMetadata, TechnicalMetadata};
use super::ortho_orm_struct::OrthoImageRow;
use super::ortho_storage_io::{get_images_dir, validate_ortho_id};
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::layers::types::LayerState;
use crate::modules::module_03::orm_schema::ortho_image;

/// Memeriksa apakah entri `ortho_image` dengan ID tertentu ada di tabel SQLite.
pub fn ortho_image_exists(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<bool, MapControllerError> {
    let found: bool = diesel::select(exists(ortho_image::table.filter(ortho_image::id.eq(id))))
        .get_result(conn)?;
    Ok(found)
}

/// Menghitung ringkasan dependensi cascade (layer SQLite) menggunakan koneksi Diesel ORM.
pub fn get_ortho_cascade_summary_with_conn(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;

    let layer_exists = layer_store::layer_exists(conn, id)?;

    Ok(DeleteOrthoSummary {
        id: id.to_string(),
        image_deleted: false,
        layer_deleted: layer_exists,
    })
}

/// Menghitung data cascade (layer terikat pada SQLite) sebelum penghapusan citra.
pub fn get_ortho_cascade_summary(
    store: &MapStore,
    id: &str,
) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;
    store.with_connection(|conn| get_ortho_cascade_summary_with_conn(conn, id))
}

/// Menghapus entri `ortho_image` beserta dependensi SQLite (`layer`)
/// dalam satu transaksi Diesel ORM. Mengembalikan `(ortho_deleted, layer_deleted)`.
pub fn delete_ortho_db_records_with_conn(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<(bool, bool), MapControllerError> {
    conn.transaction::<_, MapControllerError, _>(|tx| {
        let ortho_changes =
            diesel::delete(ortho_image::table.filter(ortho_image::id.eq(id))).execute(tx)?;
        let layer_deleted = layer_store::delete_saved_layer(tx, id)?;
        Ok((ortho_changes > 0, layer_deleted))
    })
}

/// Menghapus dependensi SQLite (`ortho_image` dan `layer` terikat)
/// dalam satu transaksi Diesel ORM via [`MapStore`].
pub fn delete_ortho_db_dependents(
    store: &MapStore,
    id: &str,
) -> Result<(bool, bool), MapControllerError> {
    store.with_connection(|conn| delete_ortho_db_records_with_conn(conn, id))
}

/// Fungsi murni: mengekstrak `image_id` dari nama folder karantina `.trash_{id}_{timestamp}`.
fn parse_quarantined_image_id(folder_name: &str) -> Option<&str> {
    let without_prefix = folder_name.strip_prefix(".trash_")?;
    Some(match without_prefix.rfind('_') {
        Some(last_under) => &without_prefix[..last_under],
        None => without_prefix,
    })
}

/// Fungsi murni: menentukan apakah nama folder sesuai pola ID `ortho_*` atau `raster_*`.
fn is_managed_image_folder(folder_name: &str) -> bool {
    if folder_name.starts_with('.') {
        return false;
    }
    let is_ortho = validate_ortho_id(folder_name).is_ok();
    let is_raster = folder_name
        .strip_prefix("raster_")
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    is_ortho || is_raster
}

/// Migrasi satu-kali dan idempoten dari berkas `meta.json` / `metadata.json` legacy di disk
/// ke tabel SQLite `ortho_image`, lalu menghapus berkas JSON lama agar disk bebas storage JSON.
pub fn migrate_legacy_ortho_json_in_dir(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<usize, MapControllerError> {
    if !images_dir.is_dir() {
        return Ok(0);
    }
    let Ok(entries) = fs::read_dir(images_dir) else {
        return Ok(0);
    };

    let now = chrono::Utc::now().to_rfc3339();

    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            (path.is_dir() && is_managed_image_folder(&name)).then_some((name, path))
        })
        .try_fold(0usize, |migrated, (folder_name, path)| {
            let meta_file = path.join("meta.json");
            let tech_file = path.join("metadata.json");
            if !meta_file.is_file() {
                if tech_file.is_file() {
                    let _ = fs::remove_file(&tech_file);
                }
                return Ok(migrated);
            }

            let parsed_meta = fs::read_to_string(&meta_file)
                .ok()
                .and_then(|raw| serde_json::from_str::<StoredImageMetadata>(&raw).ok())
                .map(|meta| {
                    if meta.id.is_empty() {
                        StoredImageMetadata {
                            id: folder_name.clone(),
                            ..meta
                        }
                    } else {
                        meta
                    }
                });

            let Some(meta) = parsed_meta else {
                return Ok(migrated);
            };

            let parsed_tech = tech_file
                .is_file()
                .then(|| fs::read_to_string(&tech_file).ok())
                .flatten()
                .and_then(|raw| serde_json::from_str::<TechnicalMetadata>(&raw).ok());

            let row = OrthoImageRow::from_metadata(&meta, parsed_tech.as_ref(), None, None, &now)?;
            let inserted = diesel::insert_into(ortho_image::table)
                .values(&row)
                .on_conflict(ortho_image::id)
                .do_nothing()
                .execute(conn)?;

            // Bersihkan berkas JSON legacy setelah data aman tersimpan di SQLite
            let _ = fs::remove_file(&meta_file);
            if tech_file.is_file() {
                let _ = fs::remove_file(&tech_file);
            }

            Ok(migrated + usize::from(inserted > 0))
        })
}

/// Menangani sisa folder karantina `.trash_*` terhadap keberadaan baris `ortho_image`/`layer` di SQLite.
fn reconcile_quarantined_folders(conn: &mut SqliteConnection, images_dir: &Path) {
    if !images_dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(images_dir) else {
        return;
    };

    entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .for_each(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(image_id) = parse_quarantined_image_id(&name) else {
                return;
            };

            let still_registered = ortho_image_exists(conn, image_id).unwrap_or(false)
                || layer_store::layer_exists(conn, image_id).unwrap_or(false);
            if still_registered {
                let restored_dir = images_dir.join(image_id);
                if !restored_dir.exists() {
                    let _ = fs::rename(&path, &restored_dir);
                } else {
                    let _ = fs::remove_dir_all(&path);
                }
            } else {
                let _ = fs::remove_dir_all(&path);
            }
        });
}

/// Auto-heal: mendaftarkan ulang layer raster yang hilang di tabel `layer`
/// berdasarkan baris yang ada di tabel SQLite `ortho_image`.
fn auto_heal_missing_layers(conn: &mut SqliteConnection) -> Result<(), MapControllerError> {
    let ortho_rows: Vec<(String, String, Option<String>)> = ortho_image::table
        .select((
            ortho_image::id,
            ortho_image::filename,
            ortho_image::project_id,
        ))
        .load(conn)?;

    ortho_rows
        .into_iter()
        .for_each(|(id, filename, project_id)| {
            if layer_store::layer_exists(conn, &id).unwrap_or(false) {
                return;
            }
            let layer_state = LayerState {
                layer_id: id.clone(),
                layer_name: filename,
                category: "raster".to_string(),
                is_visible: true,
                opacity: 1.0,
                z_index: 10,
                source_type: Some("raster".to_string()),
                source_id: Some(id),
                project_id,
                session_id: None,
            };
            let _ = layer_store::save_layer(conn, &layer_state);
        });

    Ok(())
}

/// Menghapus row layer raster yatim di SQLite yang ID-nya sudah tidak terdaftar di `ortho_image`
/// maupun di direktori `images/result_image/`.
fn remove_orphan_raster_layers(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<(), MapControllerError> {
    let saved_layers = layer_store::get_saved_layers(conn)?;
    let known_ortho_ids: HashSet<String> = ortho_image::table
        .select(ortho_image::id)
        .load::<String>(conn)?
        .into_iter()
        .collect();
    let result_img_dir = images_dir.join("result_image");

    let orphan_ids: Vec<String> = saved_layers
        .into_iter()
        .filter(|layer_state| {
            let is_ortho = validate_ortho_id(&layer_state.layer_id).is_ok();
            let is_raster = layer_state.layer_id.starts_with("raster_");
            (is_ortho || is_raster) && layer_state.category == "raster"
        })
        .filter(|layer_state| !known_ortho_ids.contains(&layer_state.layer_id))
        .filter(|layer_state| {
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
            !found_in_result
        })
        .map(|layer_state| layer_state.layer_id)
        .collect();

    orphan_ids.iter().for_each(|orphan_id| {
        let _ = layer_store::delete_saved_layer(conn, orphan_id);
    });

    Ok(())
}

/// Rekonsiliasi konsistensi direktori citra dengan tabel SQLite `ortho_image` dan `layer`.
pub fn reconcile_storage_layers_in_dir(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<(), MapControllerError> {
    let _ = migrate_legacy_ortho_json_in_dir(conn, images_dir)?;
    reconcile_quarantined_folders(conn, images_dir);
    auto_heal_missing_layers(conn)?;
    remove_orphan_raster_layers(conn, images_dir)
}

/// Merekonsiliasi tabel SQLite `ortho_image` & `layer` terhadap direktori citra aplikasi.
pub fn reconcile_storage_layers_with_conn(
    conn: &mut SqliteConnection,
) -> Result<(), MapControllerError> {
    let images_dir = get_images_dir();
    reconcile_storage_layers_in_dir(conn, &images_dir)
}

/// Merekonsiliasi `map_storage/images` terhadap SQLite via [`MapStore`].
pub fn reconcile_storage_layers(store: &MapStore) -> Result<(), MapControllerError> {
    store.with_connection(reconcile_storage_layers_with_conn)
}

/// Mendaftarkan konfigurasi layer orthomosaic baru ke tabel SQLite `layer` menggunakan koneksi eksplisit.
pub fn register_ortho_layer_with_conn(
    conn: &mut SqliteConnection,
    image_id: &str,
    layer_name: &str,
    project_id: Option<&str>,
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
        project_id: super::ortho_scope_logic::normalize_project_scope(project_id),
        session_id: None,
    };

    layer_store::save_layer(conn, &layer_state)?;
    Ok(layer_state)
}
