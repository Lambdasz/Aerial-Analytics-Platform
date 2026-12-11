//! Layanan persistensi SQLite berbasis Diesel ORM dan manajemen berkas biner citra
//! ortomosaik/raster (`map_storage/images/{id}/`).
//!
//! Seluruh metadata citra (`StoredImageMetadata` dan `TechnicalMetadata`) disimpan pada
//! tabel SQLite `ortho_image`, sedangkan direktori disk hanya menyimpan berkas biner
//! citra (`original.*`, `display.png`, `display.jpg`).
//!
//! Daftar Fungsi:
//! - `get_images_dir`: Mengambil direktori root berkas biner citra (`map_storage/images/`).
//! - `save_ortho_image` / `save_ortho_image_with_conn`: Upsert metadata citra ke tabel `ortho_image`.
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

use super::image_pipeline::process_image_import;
use super::job_lifecycle_io::save_job_record_with_conn;
pub use super::ortho_layer_sync_io::{
    delete_ortho_db_dependents, delete_ortho_db_records_with_conn, get_ortho_cascade_summary,
    get_ortho_cascade_summary_with_conn, migrate_legacy_ortho_json_in_dir, ortho_image_exists,
    reconcile_storage_layers, reconcile_storage_layers_in_dir, reconcile_storage_layers_with_conn,
    register_ortho_layer, register_ortho_layer_with_conn,
};
use super::ortho_metadata_struct::{
    DeleteOrthoSummary, ImageCategory, ImportImagePayload, JobRecord, StoredImageMetadata,
    TechnicalMetadata, UpdateOrthoImagePayload,
};
use super::ortho_orm_struct::{apply_ortho_image_update, OrthoImageRow};
use crate::modules::module_03::db_io;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::orm_schema::ortho_image;
use crate::modules::module_03::storage_utils::{get_storage_root, sanitize_filename};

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
            "ID citra '{}' tidak valid. Format harus memenuhi regex ^ortho_[0-9]+$",
            id
        )));
    }

    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(MapControllerError::InvalidGeometry(format!(
            "ID citra '{}' mengandung karakter path traversal terlarang",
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
pub fn save_ortho_image_with_conn(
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
    let mut row =
        OrthoImageRow::from_metadata(meta, technical_meta, prev_project, prev_session, &now)?;
    if row.technical_metadata.is_none() {
        row.technical_metadata = prev_tech;
    }

    diesel::insert_into(ortho_image::table)
        .values(&row)
        .on_conflict(ortho_image::id)
        .do_update()
        .set((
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

/// Menyimpan atau memperbarui metadata citra ke tabel SQLite `ortho_image` (koneksi global).
pub fn save_ortho_image(
    meta: &StoredImageMetadata,
    technical_meta: Option<&TechnicalMetadata>,
) -> Result<(), MapControllerError> {
    db_io::with_global_db_connection(|conn| save_ortho_image_with_conn(conn, meta, technical_meta))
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
        let _ = register_ortho_layer_with_conn(tx, &meta.id, layer_name)?;
        if let Some(record) = job_record {
            save_job_record_with_conn(tx, record)?;
        }
        Ok(())
    })
}

/// Menjalankan transaksi commit hasil impor citra menggunakan koneksi SQLite global.
pub fn commit_imported_ortho(
    meta: &StoredImageMetadata,
    technical_meta: Option<&TechnicalMetadata>,
    layer_name: &str,
    job_record: Option<&JobRecord>,
) -> Result<(), MapControllerError> {
    db_io::with_global_db_connection(|conn| {
        commit_imported_ortho_with_conn(conn, meta, technical_meta, layer_name, job_record)
    })
}

/// Mengimpor citra orthomosaic baru (JPG/PNG) beserta koordinat WGS84.
pub fn import_ortho_image(
    payload: ImportImagePayload,
) -> Result<StoredImageMetadata, MapControllerError> {
    process_image_import(payload)
}

/// Menyalin berkas citra biner ke storage dan menyimpan metadatanya ke tabel SQLite `ortho_image`.
pub fn save_image_from_path(source_path: &str) -> Result<StoredImageMetadata, MapControllerError> {
    let src = Path::new(source_path);
    let size_bytes = super::image_pipeline::validate_image_file_size(src)?;
    let ext = super::image_pipeline::validate_magic_bytes(src)?;
    let (width, height) = super::image_pipeline::validate_image_dimensions(src)?;

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let image_id = format!("raster_{}", now_ms);
    let target_dir = get_images_dir().join(&image_id);
    fs::create_dir_all(&target_dir)?;

    let original_file = target_dir.join(format!("original.{}", ext));
    fs::copy(src, &original_file)?;

    let (display_path, display_size_bytes) = match super::image_pipeline::generate_display_preview(
        &original_file,
        &target_dir,
        width,
        height,
    ) {
        Ok((p, size)) => (Some(p), Some(size)),
        Err(_) => (None, None),
    };
    let display_dimensions =
        display_path.and_then(|p| image::image_dimensions(p).ok().map(|(w, h)| [w, h]));

    let raw_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&image_id)
        .to_string();

    let web_display_url = format!("/map_storage/images/{}/display.jpg", image_id);
    let web_original_url = format!("/map_storage/images/{}/original.{}", image_id, ext);

    let meta = StoredImageMetadata {
        schema_version: 1,
        id: image_id.clone(),
        filename: raw_name,
        category: ImageCategory::Raster,
        extension: ext,
        file_path: web_original_url,
        size_bytes,
        dimensions: Some([width, height]),
        thumbnail_url: Some(web_display_url),
        bounds: None,
        aspect_ratio: Some(width as f64 / height as f64),
        display_size_bytes,
        display_dimensions,
        warnings: None,
        imported_at: Some(chrono::Utc::now().to_rfc3339()),
        updated_at: None,
        is_corrupted: Some(false),
    };

    if let Err(err) = save_ortho_image(&meta, None) {
        let _ = fs::remove_dir_all(&target_dir);
        return Err(err);
    }

    Ok(meta)
}

/// Menyimpan bytes citra langsung ke storage biner dan tabel SQLite `ortho_image`.
pub fn save_image(filename: &str, data: &[u8]) -> Result<StoredImageMetadata, MapControllerError> {
    let temp_dir = tempfile::tempdir()?;
    let temp_file = temp_dir.path().join(filename);
    fs::write(&temp_file, data)?;
    save_image_from_path(&temp_file.to_string_lossy())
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

/// Mengambil daftar seluruh citra dari tabel SQLite `ortho_image` ditambah foto hasil analisis,
/// terurut descending (terbaru di atas).
pub fn list_ortho_images_with_conn(
    conn: &mut SqliteConnection,
    images_dir: &Path,
) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
    let rows: Vec<OrthoImageRow> = ortho_image::table
        .order(ortho_image::imported_at.desc())
        .select(OrthoImageRow::as_select())
        .load(conn)?;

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

/// Mengambil daftar seluruh citra orthomosaic terurut descending menggunakan koneksi global.
pub fn list_ortho_images() -> Result<Vec<StoredImageMetadata>, MapControllerError> {
    let images_dir = get_images_dir();
    db_io::with_global_db_connection(|conn| list_ortho_images_with_conn(conn, &images_dir))
}

/// Mengambil daftar seluruh citra orthomosaic yang tersimpan di SQLite.
pub fn get_saved_images() -> Result<Vec<StoredImageMetadata>, MapControllerError> {
    list_ortho_images()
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
        .ok_or_else(|| {
            MapControllerError::NotFound(format!("Citra dengan ID '{}' tidak ditemukan", id))
        })?;

    let (is_corrupted, fallback_size) = inspect_binary_assets(images_dir, &row.id);
    Ok(row.into_metadata(is_corrupted, fallback_size))
}

/// Mengambil satu metadata citra berdasarkan ID menggunakan koneksi global.
pub fn get_ortho_image(id: &str) -> Result<StoredImageMetadata, MapControllerError> {
    let images_dir = get_images_dir();
    db_io::with_global_db_connection(|conn| get_ortho_image_with_conn(conn, &images_dir, id))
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

/// Memperbarui nama dan koordinat bounds citra orthomosaic menggunakan koneksi global.
pub fn update_ortho_image(
    payload: UpdateOrthoImagePayload,
) -> Result<StoredImageMetadata, MapControllerError> {
    let images_dir = get_images_dir();
    db_io::with_global_db_connection(|conn| {
        update_ortho_image_with_conn(conn, &images_dir, payload)
    })
}

/// Menghapus satu citra orthomosaic secara tuntas dengan mekanisme 2 fase:
/// 1. Karantina folder biner citra via rename atomik (`.trash_{id}_{timestamp}`) jika ada.
/// 2. Hapus `ortho_image`, `layer`, dan `annotation` terikat dalam satu transaksi Diesel ORM.
/// 3. Hapus permanen folder karantina (atau rollback rename jika transaksi SQLite gagal).
pub fn delete_ortho_image_single(id: &str) -> Result<DeleteOrthoSummary, MapControllerError> {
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
            MapControllerError::StorageError(format!("Gagal memindahkan folder ke karantina: {e}"))
        })?;
    }

    match delete_ortho_db_dependents(id) {
        Ok((ortho_deleted, layer_deleted, anno_count)) => {
            if !has_folder && !ortho_deleted {
                return Err(MapControllerError::NotFound(format!(
                    "Citra dengan ID '{}' tidak ditemukan",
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
                annotations_deleted_count: anno_count,
            })
        }
        Err(err) => {
            if has_folder {
                let _ = fs::rename(&trash_dir, &image_dir);
            }
            Err(MapControllerError::StorageError(format!(
                "Penghapusan gagal di tengah proses dan berhasil di-rollback: {err}"
            )))
        }
    }
}

/// Menghapus citra dari storage berdasarkan nama folder / image_id (legacy fallback).
pub fn delete_saved_image(category: &str, filename: &str) -> Result<bool, MapControllerError> {
    let safe_cat = sanitize_filename(category);
    let safe_id = sanitize_filename(filename);
    let stem = Path::new(&safe_id)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&safe_id);

    let mut deleted = false;

    for dir_name in &[stem, &safe_id] {
        let target_dir = get_images_dir().join(dir_name);
        if target_dir.exists() && target_dir.is_dir() {
            fs::remove_dir_all(&target_dir)?;
            deleted = true;
        }
    }

    let legacy_dir = get_images_dir().join(&safe_cat).join(&safe_id);
    if legacy_dir.exists() && legacy_dir.is_file() {
        let _ = fs::remove_file(&legacy_dir);
        deleted = true;
    }

    let db_deleted = db_io::with_global_db_connection(|conn| {
        conn.transaction::<_, MapControllerError, _>(|tx| {
            let mut any = false;
            for key in [filename, stem, &safe_id] {
                let o = diesel::delete(ortho_image::table.filter(ortho_image::id.eq(key)))
                    .execute(tx)?;
                let l = layer_store::delete_saved_layer(tx, key)?;
                any |= o > 0 || l;
            }
            Ok(any)
        })
    })
    .unwrap_or(false);

    Ok(deleted || db_deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::ortho_source::job_lifecycle_io::load_job_record_with_conn;
    use crate::modules::module_03::ortho_source::ortho_metadata_struct::BoundsMetadata;
    use crate::modules::module_03::tests::open_in_memory_orm_db;

    fn sample_ortho(id: &str, filename: &str) -> StoredImageMetadata {
        StoredImageMetadata {
            schema_version: 1,
            id: id.to_string(),
            filename: filename.to_string(),
            category: ImageCategory::Ortho,
            extension: "png".to_string(),
            file_path: format!("/map_storage/images/{id}/display.png"),
            size_bytes: 4096,
            dimensions: Some([2000, 1500]),
            thumbnail_url: Some(format!("/map_storage/images/{id}/display.png")),
            bounds: Some([[-1.25, 116.80], [-1.20, 116.85]]),
            aspect_ratio: Some(2000.0 / 1500.0),
            display_size_bytes: Some(2048),
            display_dimensions: Some([1000, 750]),
            warnings: Some(vec!["Contoh peringatan".to_string()]),
            imported_at: Some("2026-12-06T08:00:00Z".to_string()),
            updated_at: None,
            is_corrupted: Some(false),
        }
    }

    #[test]
    fn test_ortho_sqlite_crud_and_acid_commit_and_layer_sync() {
        let mut conn = open_in_memory_orm_db();
        let temp = tempfile::tempdir().expect("tempdir");
        let images_dir = temp.path();

        let id = "ortho_1799000000001";
        let asset_dir = images_dir.join(id);
        fs::create_dir_all(&asset_dir).expect("create asset dir");
        fs::write(asset_dir.join("display.png"), b"fake-png-bytes").expect("write display");

        let meta = sample_ortho(id, "Blok Sawit Utara");
        let tech = TechnicalMetadata {
            schema_version: 1,
            image_id: id.to_string(),
            import_mode: "B".to_string(),
            source_format: "geotiff".to_string(),
            source_filename: "Blok Sawit Utara".to_string(),
            source_dimensions: [2000, 1500],
            display_dimensions: [1000, 750],
            source_file_size_bytes: 4096,
            display_file_size_bytes: 2048,
            display_format: "png".to_string(),
            bounds: BoundsMetadata {
                south: -1.25,
                west: 116.80,
                north: -1.20,
                east: 116.85,
                source: "geotiff".to_string(),
            },
            source_crs: "EPSG:4326".to_string(),
            exif_summary: None,
            tiff_technical_details: None,
            imported_at: "2026-12-06T08:00:00Z".to_string(),
            warnings: vec![],
        };
        let final_job = JobRecord {
            job_id: "job_ortho_1".to_string(),
            status: "completed".to_string(),
            stage: "selesai".to_string(),
            progress_percent: 100.0,
            message: "Berhasil".to_string(),
            created_at: "2026-12-06T07:59:00Z".to_string(),
            updated_at: "2026-12-06T08:00:00Z".to_string(),
            error: None,
            result_image_id: Some(id.to_string()),
        };

        commit_imported_ortho_with_conn(
            &mut conn,
            &meta,
            Some(&tech),
            "Blok Sawit Utara",
            Some(&final_job),
        )
        .expect("acid commit");

        let listed = list_ortho_images_with_conn(&mut conn, images_dir).expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].filename, "Blok Sawit Utara");
        assert_eq!(listed[0].is_corrupted, Some(false));

        let loaded_job = load_job_record_with_conn(&mut conn, "job_ortho_1")
            .expect("load job")
            .expect("job exists");
        assert_eq!(loaded_job.result_image_id.as_deref(), Some(id));

        let updated = update_ortho_image_with_conn(
            &mut conn,
            images_dir,
            UpdateOrthoImagePayload {
                id: id.to_string(),
                filename: Some("Blok Sawit Revisi".to_string()),
                west: Some(116.81),
                south: None,
                east: None,
                north: None,
            },
        )
        .expect("update");
        assert_eq!(updated.filename, "Blok Sawit Revisi");
        assert_eq!(updated.bounds, Some([[-1.25, 116.81], [-1.20, 116.85]]));

        let layers = layer_store::get_saved_layers(&mut conn).expect("layers");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].layer_name, "Blok Sawit Revisi");

        // Hapus berkas biner di disk -> is_corrupted harus menjadi true
        fs::remove_dir_all(&asset_dir).expect("remove binary dir");
        let after_missing = get_ortho_image_with_conn(&mut conn, images_dir, id).expect("get");
        assert_eq!(after_missing.is_corrupted, Some(true));

        let (ortho_deleted, layer_deleted, _) =
            delete_ortho_db_records_with_conn(&mut conn, id).expect("delete db records");
        assert!(ortho_deleted);
        assert!(layer_deleted);
        assert!(get_ortho_image_with_conn(&mut conn, images_dir, id).is_err());

        // ON DELETE SET NULL: riwayat import_job tetap aman dan result_image_id menjadi None
        let job_after_delete = load_job_record_with_conn(&mut conn, "job_ortho_1")
            .expect("load job after ortho delete")
            .expect("job row preserved");
        assert_eq!(job_after_delete.result_image_id, None);
    }
}
