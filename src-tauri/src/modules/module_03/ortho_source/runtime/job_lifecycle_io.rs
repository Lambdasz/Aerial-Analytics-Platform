//! Async import job lifecycle management, atomic registry, cancellation, staging directory RAII guards, and startup crash cleanup via Diesel ORM SQLite.
//!
//! Rust stdlib & crate notes: uses `std::sync::{Arc, Mutex, OnceLock, atomic::AtomicBool}`,
//! the `core::ops::Drop` trait (RAII `StagingGuard` & `JobRegistrationGuard`),
//! and Diesel ORM SQLite for persisting job status in the `import_job` table.
//!
//! Structs & Functions:
//! - `CancellationToken`: Thread-safe cancellation token for long-running image import workflows.
//! - `JobRegistrationGuard`: RAII guard that registers and releases the active cancellation token.
//! - `StagingGuard`: RAII guard that automatically deletes the temporary staging folder when leaving scope or on failure.
//! - `save_job_record` / `save_job_record_with_conn`: Saves or updates job progress records in the SQLite `import_job` table.
//! - `load_job_record` / `load_job_record_with_conn`: Reads job progress status from SQLite by `job_id`.
//! - `cleanup_stale_import_jobs` / `cleanup_stale_import_jobs_with_conn`: Detects and recovers jobs left dangling after an application crash.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::super::ortho_constants::MAX_JOB_HISTORY_RETENTION;
use super::super::ortho_metadata_struct::JobRecord;
use super::super::storage::ortho_orm_struct::ImportJobRow;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::orm_schema::import_job;
use crate::modules::module_03::storage_utils::get_storage_root;

/// Thread-safe cancellation token for asynchronous workflows.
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

/// RAII guard for a staging directory.
/// If dropped before `disarm()` is called (e.g., due to a panic or error),
/// the staging folder is automatically removed without leaving leftover files on disk.
pub struct StagingGuard {
    staging_dir: PathBuf,
    disarmed: bool,
}

impl StagingGuard {
    /// Creates a `StagingGuard` with a folder path safely derived from `job_id`,
    /// guaranteed to live directly under `map_storage/images/.staging_{job_id}`.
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
        let staging_dir =
            super::super::store::get_images_dir().join(format!(".staging_{}", safe_id));
        Ok(Self {
            staging_dir,
            disarmed: false,
        })
    }

    /// Returns a reference to the monitored staging directory path.
    pub fn staging_dir(&self) -> &Path {
        &self.staging_dir
    }

    /// Disables automatic cleanup (called after the point-of-no-return rename succeeds).
    pub fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for StagingGuard {
    /// Automatically purges staging directory upon drop if guard has not been disarmed.
    fn drop(&mut self) {
        if !self.disarmed && self.staging_dir.exists() {
            // Safety boundary: only delete if directly inside images_dir and prefixed with .staging_
            let images_dir = super::super::store::get_images_dir();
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

/// RAII guard for releasing the active job slot in the global registry.
/// Guarantees the job slot is always released when the worker thread completes, errors, cancels, or panics.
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

/// Internal registry entry for an active job.
struct ActiveJobEntry {
    job_id: String,
    token: CancellationToken,
}

/// Global registry limiting execution to only 1 active job at a time.
static ACTIVE_JOB_REGISTRY: OnceLock<Mutex<Option<ActiveJobEntry>>> = OnceLock::new();

/// Returns the global static mutex guarding active job registry slots.
fn get_registry() -> &'static Mutex<Option<ActiveJobEntry>> {
    ACTIVE_JOB_REGISTRY.get_or_init(|| Mutex::new(None))
}

/// Attempts to register a new job. If another job is already active, returns `JobSedangBerjalan`.
pub fn try_acquire_job(job_id: &str) -> Result<CancellationToken, OrthoImportError> {
    // Technical reason for `let mut reg`: `MutexGuard` requires mutable access (`DerefMut`) to write the active job registry slot.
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

/// Releases the active job registry lock when a job finishes, fails, or is cancelled.
pub fn release_job(job_id: &str) {
    if let Ok(mut reg) = get_registry().lock() {
        if let Some(existing) = reg.as_ref() {
            if existing.job_id == job_id {
                *reg = None;
            }
        }
    }
}

/// Retrieves the cancellation token for the active job if its ID matches.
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

/// Saves or updates job status data in the SQLite `import_job` table via Diesel ORM.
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

/// Saves or updates job status data in the SQLite `import_job` table via [`MapStore`].
pub fn save_job_record(store: &MapStore, record: &JobRecord) -> Result<(), OrthoImportError> {
    store
        .with_connection(|conn| save_job_record_with_conn(conn, record).map_err(Into::into))
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}

/// Reads a single job record from the SQLite `import_job` table by `job_id`.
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

/// Reads a single job record from the SQLite `import_job` table via [`MapStore`].
pub fn load_job_record(
    store: &MapStore,
    job_id: &str,
) -> Result<Option<JobRecord>, OrthoImportError> {
    store
        .with_connection(|conn| load_job_record_with_conn(conn, job_id).map_err(Into::into))
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}

/// Pure: Checks if a directory path is an import crash staging folder (`.staging_*`).
fn is_staging_dir(path: &Path) -> bool {
    path.is_dir()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.starts_with(".staging_"))
}

/// Removes any leftover `.staging_*` directories inside `images_dir`.
fn remove_stale_staging_dirs(images_dir: &Path) {
    if !images_dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(images_dir) else {
        return;
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_staging_dir(path))
        .for_each(|path| {
            let _ = fs::remove_dir_all(path);
        });
}

/// Startup cleanup with explicit dependency injection (SQLite connection and directory paths):
/// 1. Marks all `"running"` jobs as `"interrupted"` in the `import_job` table.
/// 2. Enforces retention of the latest `MAX_JOB_HISTORY_RETENTION` (20) jobs in `import_job`.
/// 3. Deletes any leftover crash staging folders `map_storage/images/.staging_*`.
/// 4. Removes the legacy `map_storage/.jobs/` directory if still present on disk.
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

    remove_stale_staging_dirs(images_dir);
    if legacy_jobs_dir.exists() {
        let _ = fs::remove_dir_all(legacy_jobs_dir);
    }

    Ok(())
}

/// Startup cleanup for the SQLite `import_job` table, `.staging_*` directories, and legacy `.jobs/` leftovers.
pub fn cleanup_stale_import_jobs(store: &MapStore) -> Result<(), OrthoImportError> {
    let images_dir = super::super::store::get_images_dir();
    let legacy_jobs_dir = get_storage_root().join(".jobs");
    store
        .with_connection(|conn| {
            cleanup_stale_import_jobs_with_conn(conn, &images_dir, &legacy_jobs_dir)
                .map_err(Into::into)
        })
        .map_err(|e| OrthoImportError::InternalError(e.to_string()))
}
