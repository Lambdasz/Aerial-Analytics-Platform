//! Layanan persistensi SQLite berbasis Diesel ORM dan manajemen berkas biner citra
//! ortomosaik/raster (`map_storage/images/{id}/`).
//!
//! Seluruh metadata citra (`StoredImageMetadata` dan `TechnicalMetadata`) disimpan pada
//! tabel SQLite `ortho_image`, sedangkan direktori disk hanya menyimpan berkas biner
//! citra (`original.*`, `display.png`, `display.jpg`).
//!
//! Daftar Fungsi:
//! - `get_images_dir`: Mengambil direktori root berkas biner citra (`map_storage/images/`).
//! - `save_ortho_image_with_conn`: Upsert metadata citra ke tabel `ortho_image`.
//! - `commit_imported_ortho` / `commit_imported_ortho_with_conn`: Transaksi ACID untuk menyimpan
//!   `ortho_image`, mendaftarkan `layer`, dan menyelesaikan `import_job`.
//! - `list_ortho_images` / `list_ortho_images_with_conn`: Mengambil daftar seluruh citra dari SQLite.
//! - `get_ortho_image` / `get_ortho_image_with_conn`: Mengambil satu metadata citra berdasarkan ID.
//! - `update_ortho_image` / `update_ortho_image_with_conn`: Memperbarui nama/bounds secara transaksional.
//! - `delete_ortho_image_single`: Menghapus folder biner & baris SQLite (`ortho_image`, `layer`, `annotation`) secara 2-fase.

use std::fs;
use std::path::{Path, PathBuf};

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::job_lifecycle_io::save_job_record_with_conn;
pub use super::ortho_layer_sync_io::{
    delete_ortho_db_dependents, delete_ortho_db_records_with_conn, get_ortho_cascade_summary,
    get_ortho_cascade_summary_with_conn, migrate_legacy_ortho_json_in_dir, ortho_image_exists,
    reconcile_storage_layers, reconcile_storage_layers_in_dir, reconcile_storage_layers_with_conn,
    register_ortho_layer_with_conn,
};
use super::ortho_metadata_struct::{
    DeleteOrthoSummary, ImageCategory, JobRecord, StoredImageMetadata, TechnicalMetadata,
    UpdateOrthoImagePayload,
};
use super::ortho_orm_struct::{apply_ortho_image_update, OrthoImageRow};
use super::ortho_scope_logic::{normalize_project_scope, resolve_ortho_project_id};
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::orm_schema::ortho_image;
use crate::modules::module_03::storage_utils::get_storage_root;

/// Mengembalikan direktori root penyimpanan berkas biner citra (`map_storage/images/`).
pub fn get_images_dir() -> PathBuf {
    let dir = get_storage_root().join("images");
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    dir
}

/// Memvalidasi ID citra dengan allowlist regex `^ortho_[0-9]+$` serta pencegahan path traversal.
pub fn validate_ortho_id(id: &str) -> Result<(), MapControllerError> {
    let is_valid_pattern = id
        .strip_prefix("ortho_")
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));

    if !is_valid_pattern {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Invalid image ID '{}'. Format must match ^ortho_[0-9]+$",
            id
        )));
    }

    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Image ID '{}' contains forbidden path traversal characters",
            id
        )));
    }

    Ok(())
}

/// Memeriksa keberadaan berkas biner citra pada folder `images_dir/{id}/` dan ukuran display fallback.
fn inspect_binary_assets(images_dir: &Path, image_id: &str) -> (bool, Option<u64>) {
    let target_dir = images_dir.join(image_id);
    if !target_dir.is_dir() {
        return (true, None);
    }

    let display_candidates = [
        target_dir.join("display.png"),
        target_dir.join("display.jpg"),
    ];
    let display_size = display_candidates
        .iter()
        .find(|p| p.is_file())
        .and_then(|p| fs::metadata(p).ok().map(|m| m.len()));

    let has_any_binary = display_size.is_some()
        || ["tif", "tiff", "png", "jpg", "jpeg"]
            .iter()
            .any(|ext| target_dir.join(format!("original.{ext}")).is_file());

    (!has_any_binary, display_size)
}

/// Menyimpan atau memperbarui metadata citra ke tabel SQLite `ortho_image` via Diesel ORM.
fn save_ortho_image_with_conn(
    conn: &mut SqliteConnection,
    meta: &StoredImageMetadata,
    technical_meta: Option<&TechnicalMetadata>,
) -> Result<(), MapControllerError> {
    let now = chrono::Utc::now().to_rfc3339();
    let existing: Option<(Option<String>, Option<String>, Option<String>)> = ortho_image::table
        .filter(ortho_image::id.eq(&meta.id))
        .select((
            ortho_image::project_id,
            ortho_image::session_id,
            ortho_image::technical_metadata,
        ))
        .first(conn)
        .optional()?;

    let (prev_project, prev_session, prev_tech) = existing.unwrap_or((None, None, None));
    let resolved_project =
        resolve_ortho_project_id(meta.project_id.as_deref(), prev_project.as_deref());
    let base_row =
        OrthoImageRow::from_metadata(meta, technical_meta, resolved_project, prev_session, &now)?;
    let row = OrthoImageRow {
        technical_metadata: base_row.technical_metadata.or(prev_tech),
        ..base_row
    };

    diesel::insert_into(ortho_image::table)
        .values(&row)
        .on_conflict(ortho_image::id)
        .do_update()
        .set((
            ortho_image::project_id.eq(&row.project_id),
            ortho_image::filename.eq(&row.filename),
            ortho_image::category.eq(&row.category),
            ortho_image::extension.eq(&row.extension),
            ortho_image::file_path.eq(&row.file_path),
            ortho_image::thumbnail_url.eq(&row.thumbnail_url),
            ortho_image::size_bytes.eq(row.size_bytes),
            ortho_image::display_size_bytes.eq(row.display_size_bytes),
            ortho_image::width.eq(row.width),
            ortho_image::height.eq(row.height),
            ortho_image::display_width.eq(row.display_width),
            ortho_image::display_height.eq(row.display_height),
            ortho_image::bounds_south.eq(row.bounds_south),
            ortho_image::bounds_west.eq(row.bounds_west),
            ortho_image::bounds_north.eq(row.bounds_north),
            ortho_image::bounds_east.eq(row.bounds_east),
            ortho_image::aspect_ratio.eq(row.aspect_ratio),
            ortho_image::warnings.eq(&row.warnings),
            ortho_image::technical_metadata.eq(&row.technical_metadata),
            ortho_image::updated_at.eq(&row.updated_at),
        ))
        .execute(conn)?;

    Ok(())
}

/// Menjalankan satu transaksi ACID Diesel untuk menyimpan `ortho_image`, mendaftarkan `layer`,
/// dan (opsional) memperbarui `import_job` setelah folder staging berhasil dipindah.
pub fn commit_imported_ortho_with_conn(
    conn: &mut SqliteConnection,
    meta: &StoredImageMetadata,
    technical_meta: Option<&TechnicalMetadata>,
    layer_name: &str,
    job_record: Option<&JobRecord>,
) -> Result<(), MapControllerError> {
    conn.transaction::<_, MapControllerError, _>(|tx| {
        save_ortho_image_with_conn(tx, meta, technical_meta)?;
        let _ =
            register_ortho_layer_with_conn(tx, &meta.id, layer_name, meta.project_id.as_deref())?;
        if let Some(record) = job_record {
            save_job_record_with_conn(tx, record)?;
        }
        Ok(())
    })
}

/// Menjalankan transaksi commit hasil impor citra menggunakan managed state [`MapStore`].
pub fn commit_imported_ortho(
    store: &MapStore,
    meta: &StoredImageMetadata,
    technical_meta: Option<&TechnicalMetadata>,
    layer_name: &str,
    job_record: Option<&JobRecord>,
) -> Result<(), MapControllerError> {
    store.with_connection(|conn| {
        commit_imported_ortho_with_conn(conn, meta, technical_meta, layer_name, job_record)
    })
}

/// Fungsi murni-terisolasi: memindai berkas gambar hasil analisis di `images/result_image/`
/// untuk ditampilkan pada Galeri (tanpa berkas JSON).
fn scan_result_images(images_dir: &Path) -> Vec<StoredImageMetadata> {
    let result_img_dir = images_dir.join("result_image");
    if !result_img_dir.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(&result_img_dir) else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if !p.is_file() {
                return None;
            }
            let filename = p.file_name()?.to_str()?.to_string();
            if filename.starts_with('.') {
                return None;
            }

            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("png")
                .to_string();
            let size_bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let mtime_str = p
                .metadata()
                .and_then(|m| m.modified().or_else(|_| m.created()))
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());

            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(&filename);
            let layer_id = stem
                .rfind('_')
                .map(|idx| &stem[..idx])
                .filter(|candidate| !candidate.is_empty())
                .unwrap_or(stem);

            Some(StoredImageMetadata {
                schema_version: 1,
                id: layer_id.to_string(),
                project_id: None,
                filename: filename.clone(),
                category: ImageCategory::Raster,
                extension: ext,
                file_path: format!("/map_storage/images/result_image/{filename}"),
                size_bytes,
                dimensions: None,
                thumbnail_url: Some(format!("/map_storage/images/result_image/{filename}")),
                bounds: None,
                aspect_ratio: None,
                display_size_bytes: Some(size_bytes),
                display_dimensions: None,
                warnings: None,
                imported_at: Some(mtime_str),
                updated_at: None,
                is_corrupted: Some(false),
            })
        })
        .collect()
}

/// Mengambil daftar citra dari tabel SQLite `ortho_image` untuk proyek aktif (ditambah foto hasil analisis),
/// terurut descending (terbaru di atas).
///
/// Jika `project_id` bernilai `Some(pid)`, hanya orthomosaic dengan `ortho_image.project_id == pid`
/// yang dikembalikan sehingga proyek baru tidak pernah memuat orthomosaic proyek lama.
/// Jika `project_id` bernilai `None`, tidak ada baris `ortho_image` yang dimuat.
pub fn list_ortho_images_with_conn(
    conn: &mut SqliteConnection,
    images_dir: &Path,
    project_id: Option<&str>,
) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
    let rows: Vec<OrthoImageRow> = match normalize_project_scope(project_id) {
        Some(pid) => ortho_image::table
            .filter(ortho_image::project_id.eq(pid))
            .order(ortho_image::imported_at.desc())
            .select(OrthoImageRow::as_select())
            .load(conn)?,
        None => Vec::new(),
    };

    // Alasan teknis `let mut images`: `Vec::sort_by` Rust melakukan pengurutan in-place tanpa alokasi ekstra.
    let mut images: Vec<StoredImageMetadata> = rows
        .into_iter()
        .map(|row| {
            let (is_corrupted, fallback_size) = inspect_binary_assets(images_dir, &row.id);
            row.into_metadata(is_corrupted, fallback_size)
        })
        .chain(scan_result_images(images_dir))
        .collect();

    images.sort_by(|a, b| {
        let b_key = b.imported_at.as_deref().unwrap_or(&b.id);
        let a_key = a.imported_at.as_deref().unwrap_or(&a.id);
        b_key.cmp(a_key)
    });

    Ok(images)
}

/// Mengambil daftar citra orthomosaic untuk proyek aktif terurut descending via [`MapStore`].
pub fn list_ortho_images(
    store: &MapStore,
    project_id: Option<&str>,
) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
    let images_dir = get_images_dir();
    store.with_connection(|conn| list_ortho_images_with_conn(conn, &images_dir, project_id))
}

/// Mengambil satu metadata citra berdasarkan ID dari tabel SQLite `ortho_image`.
pub fn get_ortho_image_with_conn(
    conn: &mut SqliteConnection,
    images_dir: &Path,
    id: &str,
) -> Result<StoredImageMetadata, MapControllerError> {
    validate_ortho_id(id)?;

    let row: OrthoImageRow = ortho_image::table
        .filter(ortho_image::id.eq(id))
        .select(OrthoImageRow::as_select())
        .first(conn)
        .optional()?
        .ok_or_else(|| MapControllerError::NotFound(format!("Image '{}' not found", id)))?;

    let (is_corrupted, fallback_size) = inspect_binary_assets(images_dir, &row.id);
    Ok(row.into_metadata(is_corrupted, fallback_size))
}

/// Mengambil satu metadata citra berdasarkan ID via [`MapStore`].
pub fn get_ortho_image(
    store: &MapStore,
    id: &str,
) -> Result<StoredImageMetadata, MapControllerError> {
    let images_dir = get_images_dir();
    store.with_connection(|conn| get_ortho_image_with_conn(conn, &images_dir, id))
}

/// Memperbarui nama dan koordinat bounds citra orthomosaic secara transaksional di SQLite
/// (`ortho_image` + `layer`), menjamin field immutable (`id`, `imported_at`, `schema_version`).
pub fn update_ortho_image_with_conn(
    conn: &mut SqliteConnection,
    images_dir: &Path,
    payload: UpdateOrthoImagePayload,
) -> Result<StoredImageMetadata, MapControllerError> {
    validate_ortho_id(&payload.id)?;

    let current = get_ortho_image_with_conn(conn, images_dir, &payload.id)?;
    let now = chrono::Utc::now().to_rfc3339();
    let updated = apply_ortho_image_update(&current, &payload, &now)?;

    let (bounds_south, bounds_west, bounds_north, bounds_east) = updated
        .bounds
        .map(|[[s, w], [n, e]]| (Some(s), Some(w), Some(n), Some(e)))
        .unwrap_or((None, None, None, None));

    conn.transaction::<_, MapControllerError, _>(|tx| {
        diesel::update(ortho_image::table.filter(ortho_image::id.eq(&updated.id)))
            .set((
                ortho_image::filename.eq(&updated.filename),
                ortho_image::bounds_south.eq(bounds_south),
                ortho_image::bounds_west.eq(bounds_west),
                ortho_image::bounds_north.eq(bounds_north),
                ortho_image::bounds_east.eq(bounds_east),
                ortho_image::updated_at.eq(&updated.updated_at),
            ))
            .execute(tx)?;

        let _ = layer_store::update_layer_name(tx, &updated.id, &updated.filename)?;
        Ok(())
    })?;

    let (is_corrupted, fallback_size) = inspect_binary_assets(images_dir, &updated.id);
    Ok(StoredImageMetadata {
        display_size_bytes: updated.display_size_bytes.or(fallback_size),
        is_corrupted: Some(is_corrupted),
        ..updated
    })
}

/// Memperbarui nama dan koordinat bounds citra orthomosaic via [`MapStore`].
pub fn update_ortho_image(
    store: &MapStore,
    payload: UpdateOrthoImagePayload,
) -> Result<StoredImageMetadata, MapControllerError> {
    let images_dir = get_images_dir();
    store.with_connection(|conn| update_ortho_image_with_conn(conn, &images_dir, payload))
}

/// Menghapus satu citra orthomosaic secara tuntas dengan mekanisme 2 fase:
/// 1. Karantina folder biner citra via rename atomik (`.trash_{id}_{timestamp}`) jika ada.
/// 2. Hapus `ortho_image`, `layer`, dan `annotation` terikat dalam satu transaksi Diesel ORM.
/// 3. Hapus permanen folder karantina (atau rollback rename jika transaksi SQLite gagal).
pub fn delete_ortho_image_single(
    store: &MapStore,
    id: &str,
) -> Result<DeleteOrthoSummary, MapControllerError> {
    validate_ortho_id(id)?;

    let images_dir = get_images_dir();
    let image_dir = images_dir.join(id);
    let has_folder = image_dir.is_dir();

    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let trash_dir = images_dir.join(format!(".trash_{}_{}", id, now_ts));

    if has_folder {
        fs::rename(&image_dir, &trash_dir).map_err(|e| {
            MapControllerError::StorageError(format!("Failed to move folder to quarantine: {e}"))
        })?;
    }

    match delete_ortho_db_dependents(store, id) {
        Ok((ortho_deleted, layer_deleted)) => {
            if !has_folder && !ortho_deleted {
                return Err(MapControllerError::NotFound(format!(
                    "Image '{}' not found",
                    id
                )));
            }
            if has_folder {
                let _ = fs::remove_dir_all(&trash_dir);
            }

            Ok(DeleteOrthoSummary {
                id: id.to_string(),
                image_deleted: has_folder || ortho_deleted,
                layer_deleted,
            })
        }
        Err(err) => {
            if has_folder {
                let _ = fs::rename(&trash_dir, &image_dir);
            }
            Err(MapControllerError::StorageError(format!(
                "Deletion failed mid-process and was rolled back: {err}"
            )))
        }
    }
}
