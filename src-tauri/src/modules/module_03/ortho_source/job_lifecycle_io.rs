//! Berkas ini berisi manajemen siklus hidup pekerjaan (job) impor asinkron, registri atomik, pembatalan, RAII guard direktori staging, dan pembersihan crash saat startup via Diesel ORM SQLite.
//!
//! Catatan fungsi bawaan Rust: memanfaatkan `std::sync::{Arc, Mutex, OnceLock, atomic::AtomicBool}`,
//! trait `core::ops::Drop` (RAII `StagingGuard` & `JobRegistrationGuard`),
//! serta Diesel ORM SQLite untuk persistensi status job pada tabel `import_job`.
//!
//! Daftar Struktur & Fungsi:
//! - `CancellationToken`: Token pembatalan thread-safe untuk alur kerja impor citra berdurasi panjang.
//! - `JobRegistrationGuard`: RAII guard untuk mendaftarkan dan merelease active cancellation token.
//! - `StagingGuard`: RAII guard yang otomatis menghapus folder staging sementara saat scope berakhir atau gagal.
//! - `save_job_record` / `save_job_record_with_conn`: Menyimpan atau memperbarui rekam jejak progres pekerjaan ke tabel SQLite `import_job`.
//! - `load_job_record` / `load_job_record_with_conn`: Membaca status rekam jejak pekerjaan dari SQLite berdasarkan `job_id`.
//! - `cleanup_stale_import_jobs` / `cleanup_stale_import_jobs_with_conn`: Mendeteksi dan memulihkan pekerjaan yang menggantung akibat crash aplikasi.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::ortho_constants::MAX_JOB_HISTORY_RETENTION;
use super::ortho_metadata_struct::JobRecord;
use super::ortho_orm_struct::ImportJobRow;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::orm_schema::import_job;
use crate::modules::module_03::storage_utils::get_storage_root;

/// Token pembatalan thread-safe untuk alur kerja asinkron.
#[derive(Clone, Debug)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl Default for CancellationToken {
    /// Constructs a default uncancelled cancellation token.
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    /// Creates a new cancellation token initialized to the uncancelled state.
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Sets the cancellation flag to true.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Checks whether the token has been marked as cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Guard RAII untuk folder staging.
/// Jika keluar dari scope sebelum `disarm()` dipanggil (mis. karena panic atau error),
/// folder staging otomatis dihapus tanpa meninggalkan sampah di disk.
pub struct StagingGuard {
    staging_dir: PathBuf,
    disarmed: bool,
}

impl StagingGuard {
    /// Membuat StagingGuard dengan path folder yang diturunkan secara aman dari job_id
    /// dan dijamin berada tepat di bawah `map_storage/images/.staging_{job_id}`.
    pub fn for_job(job_id: &str) -> Result<Self, OrthoImportError> {
        let safe_id: String = job_id
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if safe_id.is_empty() {
            return Err(OrthoImportError::InternalError(
                "Invalid job_id for staging folder creation".to_string(),
            ));
        }
        let staging_dir = super::store::get_images_dir().join(format!(".staging_{}", safe_id));
        Ok(Self {
            staging_dir,
            disarmed: false,
        })
    }

    /// Returns a reference to the monitored staging directory path.
    pub fn staging_dir(&self) -> &Path {
        &self.staging_dir
    }

    /// Menonaktifkan pembersihan otomatis (dipanggil setelah operasi Point-of-No-Return berhasil di-rename).
    pub fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for StagingGuard {
    /// Automatically purges staging directory upon drop if guard has not been disarmed.
    fn drop(&mut self) {
        if !self.disarmed && self.staging_dir.exists() {
            // Batasan keamanan: hanya hapus jika berada tepat di bawah images_dir dan diawali .staging_
            let images_dir = super::store::get_images_dir();
            let is_safe = self.staging_dir.starts_with(&images_dir)
                && self
                    .staging_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.starts_with(".staging_"))
                    .unwrap_or(false);

            if is_safe {
                let _ = fs::remove_dir_all(&self.staging_dir);
            } else {
                eprintln!(
                    "[WARN] StagingGuard refused to delete directory outside safe boundary: {:?}",
                    self.staging_dir
                );
            }
        }
    }
}

/// Guard RAII untuk pelepasan slot job aktif di registri global.
/// Menjamin slot job selalu dilepaskan saat thread pekerja selesai, error, dibatalkan, atau panic.
pub struct JobRegistrationGuard {
    job_id: String,
}

impl JobRegistrationGuard {
    /// Constructs a new `JobRegistrationGuard` for the specified job ID.
    pub fn new(job_id: String) -> Self {
        Self { job_id }
    }
}

impl Drop for JobRegistrationGuard {
    /// Releases the active job registration in global registry upon drop.
    fn drop(&mut self) {
        release_job(&self.job_id);
    }
}

/// Struktur registri internal untuk job aktif.
struct ActiveJobEntry {
    job_id: String,
    token: CancellationToken,
}

/// Registri global untuk membatasi eksekusi hanya 1 job aktif pada satu waktu.
static ACTIVE_JOB_REGISTRY: OnceLock<Mutex<Option<ActiveJobEntry>>> = OnceLock::new();

/// Returns the global static mutex guarding active job registry slots.
fn get_registry() -> &'static Mutex<Option<ActiveJobEntry>> {
    ACTIVE_JOB_REGISTRY.get_or_init(|| Mutex::new(None))
}

/// Mencoba mendaftarkan job baru. Jika sudah ada job aktif, mengembalikan error `JobSedangBerjalan`.
pub fn try_acquire_job(job_id: &str) -> Result<CancellationToken, OrthoImportError> {
    // Alasan teknis `let mut reg`: `MutexGuard` membutuhkan akses mutable (`DerefMut`) untuk menulis slot registri job aktif.
    let mut reg = get_registry().lock().map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to lock job registry: {}", e))
    })?;

    if let Some(existing) = reg.as_ref() {
        return Err(OrthoImportError::JobSedangBerjalan(existing.job_id.clone()));
    }

    let token = CancellationToken::new();
    *reg = Some(ActiveJobEntry {
        job_id: job_id.to_string(),
        token: token.clone(),
    });

    Ok(token)
}

/// Melepaskan lock registri job aktif saat job selesai, gagal, atau dibatalkan.
pub fn release_job(job_id: &str) {
    if let Ok(mut reg) = get_registry().lock() {
        if let Some(existing) = reg.as_ref() {
            if existing.job_id == job_id {
                *reg = None;
            }
        }
    }
}

/// Mengambil token pembatalan dari job aktif jika ID-nya cocok.
pub fn get_active_job_token(job_id: &str) -> Option<CancellationToken> {
    if let Ok(reg) = get_registry().lock() {
        if let Some(existing) = reg.as_ref() {
            if existing.job_id == job_id {
                return Some(existing.token.clone());
            }
        }
    }
    None
}

/// Menyimpan atau memperbarui data status job ke tabel SQLite `import_job` via Diesel ORM.
pub fn save_job_record_with_conn(
    conn: &mut SqliteConnection,
    record: &JobRecord,
) -> Result<(), OrthoImportError> {
    let row = ImportJobRow::from_record(record);
    diesel::insert_into(import_job::table)
        .values(&row)
        .on_conflict(import_job::job_id)
        .do_update()
        .set((
            import_job::status.eq(&row.status),
            import_job::stage.eq(&row.stage),
            import_job::progress_percent.eq(row.progress_percent),
            import_job::message.eq(&row.message),
            import_job::error.eq(&row.error),
            import_job::result_image_id.eq(&row.result_image_id),
            import_job::updated_at.eq(&row.updated_at),
        ))
        .execute(conn)
        .map_err(|e| {
            OrthoImportError::InternalError(format!("Failed to save job status to SQLite: {e}"))
        })?;
    Ok(())
}

/// Menyimpan atau memperbarui data status job ke tabel SQLite `import_job` via [`MapStore`].
pub fn save_job_record(store: &MapStore, record: &JobRecord) -> Result<(), OrthoImportError> {
    store
        .with_connection(|conn| save_job_record_with_conn(conn, record).map_err(Into::into))
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}

/// Membaca satu catatan job dari tabel SQLite `import_job` berdasarkan `job_id`.
pub fn load_job_record_with_conn(
    conn: &mut SqliteConnection,
    job_id: &str,
) -> Result<Option<JobRecord>, OrthoImportError> {
    let row: Option<ImportJobRow> = import_job::table
        .filter(import_job::job_id.eq(job_id))
        .select(ImportJobRow::as_select())
        .first(conn)
        .optional()
        .map_err(|e| {
            OrthoImportError::InternalError(format!("Failed to read job status from SQLite: {e}"))
        })?;
    Ok(row.map(ImportJobRow::into_record))
}

/// Membaca satu catatan job dari tabel SQLite `import_job` via [`MapStore`].
pub fn load_job_record(
    store: &MapStore,
    job_id: &str,
) -> Result<Option<JobRecord>, OrthoImportError> {
    store
        .with_connection(|conn| load_job_record_with_conn(conn, job_id).map_err(Into::into))
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}

/// Pembersihan startup dengan injeksi dependensi eksplisit (koneksi SQLite & path direktori):
/// 1. Mengubah seluruh job berstatus `"running"` menjadi `"interrupted"` di tabel `import_job`.
/// 2. Menerapkan retensi `MAX_JOB_HISTORY_RETENTION` (20) job terbaru di tabel `import_job`.
/// 3. Menghapus seluruh folder staging sisa crash `map_storage/images/.staging_*`.
/// 4. Menghapus direktori legacy `map_storage/.jobs/` jika masih tersisa di disk.
pub fn cleanup_stale_import_jobs_with_conn(
    conn: &mut SqliteConnection,
    images_dir: &Path,
    legacy_jobs_dir: &Path,
) -> Result<(), OrthoImportError> {
    let now = chrono::Utc::now().to_rfc3339();

    conn.transaction::<_, diesel::result::Error, _>(|tx| {
        diesel::update(import_job::table.filter(import_job::status.eq("running")))
            .set((
                import_job::status.eq("interrupted"),
                import_job::message.eq("Import interrupted due to application shutdown or crash"),
                import_job::updated_at.eq(&now),
            ))
            .execute(tx)?;

        let stale_ids: Vec<String> = import_job::table
            .order((import_job::updated_at.desc(), import_job::job_id.desc()))
            .offset(MAX_JOB_HISTORY_RETENTION as i64)
            .select(import_job::job_id)
            .load(tx)?;

        if !stale_ids.is_empty() {
            diesel::delete(import_job::table.filter(import_job::job_id.eq_any(stale_ids)))
                .execute(tx)?;
        }

        Ok(())
    })
    .map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to clean up job history in SQLite: {e}"))
    })?;

    if images_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(images_dir) {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_dir()
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|name| name.starts_with(".staging_"))
                })
                .for_each(|staging_path| {
                    let _ = fs::remove_dir_all(staging_path);
                });
        }
    }

    if legacy_jobs_dir.exists() {
        let _ = fs::remove_dir_all(legacy_jobs_dir);
    }

    Ok(())
}

/// Pembersihan startup untuk tabel SQLite `import_job`, folder `.staging_*`, dan sisa `.jobs/` legacy.
pub fn cleanup_stale_import_jobs(store: &MapStore) -> Result<(), OrthoImportError> {
    let images_dir = super::store::get_images_dir();
    let legacy_jobs_dir = get_storage_root().join(".jobs");
    store
        .with_connection(|conn| {
            cleanup_stale_import_jobs_with_conn(conn, &images_dir, &legacy_jobs_dir)
                .map_err(Into::into)
        })
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}
