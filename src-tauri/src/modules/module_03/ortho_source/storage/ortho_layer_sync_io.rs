//! Diesel ORM SQLite database synchronization for orthomosaic imagery (`ortho_source`).
//!
//! Handles cascade delete summaries, transactional deletion of dependents (`ortho_image`
//! and `layer`), one-time migration of legacy JSON files on disk into SQLite,
//! reconciliation of `map_storage/images/` against SQLite tables, and ortho layer registration.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use diesel::dsl::exists;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::super::ortho_metadata_struct::{
    DeleteOrthoSummary, StoredImageMetadata, TechnicalMetadata,
};
use super::ortho_orm_struct::OrthoImageRow;
use super::ortho_storage_io::{get_images_dir, validate_ortho_id};
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::layers::types::LayerState;
use crate::modules::module_03::orm_schema::ortho_image;

/// Checks whether an `ortho_image` entry with the given ID exists in the SQLite table.
pub fn ortho_image_exists(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<bool, MapControllerError> {
    let found: bool = diesel::select(exists(ortho_image::table.filter(ortho_image::id.eq(id))))
        .get_result(conn)?;
    Ok(found)
}

/// Computes the cascade dependency summary (SQLite layer) using a Diesel ORM connection.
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

/// Computes cascade dependency info (linked SQLite layer) before deleting an image.
pub fn get_ortho_cascade_summary(
    store: &MapStore,
    id: &str,
) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;
    store.with_connection(|conn| get_ortho_cascade_summary_with_conn(conn, id))
}

/// Deletes an `ortho_image` entry and its SQLite dependents (`layer`)
/// in a single Diesel ORM transaction. Returns `(ortho_deleted, layer_deleted)`.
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

/// Deletes SQLite dependents (`ortho_image` and linked `layer`)
/// in a single Diesel ORM transaction via [`MapStore`].
pub fn delete_ortho_db_dependents(
    store: &MapStore,
    id: &str,
) -> Result<(bool, bool), MapControllerError> {
    store.with_connection(|conn| delete_ortho_db_records_with_conn(conn, id))
}

/// Pure function: extracts `image_id` from a quarantine folder name `.trash_{id}_{timestamp}`.
fn parse_quarantined_image_id(folder_name: &str) -> Option<&str> {
    let without_prefix = folder_name.strip_prefix(".trash_")?;
    Some(match without_prefix.rfind('_') {
        Some(last_under) => &without_prefix[..last_under],
        None => without_prefix,
    })
}

/// Pure function: determines whether a folder name matches the `ortho_*` or `raster_*` ID pattern.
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

/// Migrates one legacy ortho folder's `meta.json` / `metadata.json` into SQLite and cleans up JSON files.
fn migrate_single_legacy_folder(
    conn: &mut SqliteConnection,
    folder_name: &str,
    path: &Path,
    now: &str,
) -> Result<bool, MapControllerError> {
    let meta_file = path.join("meta.json");
    let tech_file = path.join("metadata.json");
    if !meta_file.is_file() {
        if tech_file.is_file() {
            let _ = fs::remove_file(&tech_file);
        }
        return Ok(false);
    }

    let parsed_meta = fs::read_to_string(&meta_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<StoredImageMetadata>(&raw).ok())
        .map(|meta| {
            if meta.id.is_empty() {
                StoredImageMetadata {
                    id: folder_name.to_string(),
                    ..meta
                }
            } else {
                meta
            }
        });
    let Some(meta) = parsed_meta else {
        return Ok(false);
    };

    let parsed_tech = tech_file
        .is_file()
        .then(|| fs::read_to_string(&tech_file).ok())
        .flatten()
        .and_then(|raw| serde_json::from_str::<TechnicalMetadata>(&raw).ok());

    let row = OrthoImageRow::from_metadata(&meta, parsed_tech.as_ref(), None, None, now)?;
    let inserted = diesel::insert_into(ortho_image::table)
        .values(&row)
        .on_conflict(ortho_image::id)
        .do_nothing()
        .execute(conn)?;

    let _ = fs::remove_file(&meta_file);
    if tech_file.is_file() {
        let _ = fs::remove_file(&tech_file);
    }
    Ok(inserted > 0)
}

/// One-time, idempotent migration of legacy `meta.json` / `metadata.json` files on disk
/// into the SQLite `ortho_image` table, removing the old JSON files afterward.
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
            let inserted = migrate_single_legacy_folder(conn, &folder_name, &path, &now)?;
            Ok(migrated + usize::from(inserted))
        })
}

/// Reconciles leftover `.trash_*` quarantine folders against `ortho_image`/`layer` rows in SQLite.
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

/// Auto-heal: re-registers raster layers missing from the `layer` table
/// based on rows present in the SQLite `ortho_image` table.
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

/// Collects all file names inside `images/result_image/` once to avoid repeated directory reads.
fn collect_result_image_names(result_img_dir: &Path) -> Vec<String> {
    if !result_img_dir.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(result_img_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect()
}

/// Deletes orphaned raster layer rows in SQLite whose IDs are no longer registered in `ortho_image`
/// or present in `images/result_image/`.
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
    let result_image_names = collect_result_image_names(&images_dir.join("result_image"));

    let orphan_ids = saved_layers
        .into_iter()
        .filter(|layer_state| {
            let is_ortho = validate_ortho_id(&layer_state.layer_id).is_ok();
            let is_raster = layer_state.layer_id.starts_with("raster_");
            (is_ortho || is_raster) && layer_state.category == "raster"
        })
        .filter(|layer_state| !known_ortho_ids.contains(&layer_state.layer_id))
        .filter(|layer_state| {
            !result_image_names
                .iter()
                .any(|name| name.starts_with(&layer_state.layer_id))
        })
        .map(|layer_state| layer_state.layer_id);

    orphan_ids.for_each(|orphan_id| {
        let _ = layer_store::delete_saved_layer(conn, &orphan_id);
    });
    Ok(())
}

/// Reconciles image directory consistency with the SQLite `ortho_image` and `layer` tables.
pub fn reconcile_storage_layers_in_dir(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<(), MapControllerError> {
    let _ = migrate_legacy_ortho_json_in_dir(conn, images_dir)?;
    reconcile_quarantined_folders(conn, images_dir);
    auto_heal_missing_layers(conn)?;
    remove_orphan_raster_layers(conn, images_dir)
}

/// Reconciles the SQLite `ortho_image` and `layer` tables against the application image directory.
pub fn reconcile_storage_layers_with_conn(
    conn: &mut SqliteConnection,
) -> Result<(), MapControllerError> {
    let images_dir = get_images_dir();
    reconcile_storage_layers_in_dir(conn, &images_dir)
}

/// Reconciles `map_storage/images` against SQLite via [`MapStore`].
pub fn reconcile_storage_layers(store: &MapStore) -> Result<(), MapControllerError> {
    store.with_connection(reconcile_storage_layers_with_conn)
}

/// Registers a new orthomosaic layer configuration in the SQLite `layer` table using an explicit connection.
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
