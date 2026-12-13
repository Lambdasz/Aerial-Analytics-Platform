//! Berkas ini berisi logika penguncian instansi tunggal (Single-Instance File Lock) pada `map_storage/.app.lock`.
//!
//! Catatan fungsi bawaan Rust: memanfaatkan `std::fs::{OpenOptions, File, TryLockError}`,
//! `std::os::windows::fs::OpenOptionsExt` (`share_mode(0)` di Windows), `std::sync::{Mutex,
//! OnceLock, atomic::{AtomicBool, Ordering}}`, serta `std::process::id` untuk PID lock.
//!
//! Daftar Struktur & Fungsi:
//! - `AppInstanceLock`: RAII guard file lock eksklusif di level OS/kernel untuk mencegah konkurensi antar proses.
//! - `init_instance_lock`: Inisialisasi penguncian instansi saat aplikasi pertama kali boot.
//! - `is_primary_instance`: Memeriksa apakah instansi proses saat ini memegang file lock utama.
//! - `require_primary_instance`: Memastikan operasi tulis hanya dapat dilakukan oleh instansi aplikasi utama.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::storage_utils::get_storage_root;

/// Guard penguncian eksklusif file instance aplikasi.
/// Saat struct ini di-drop, OS otomatis melepaskan lock file.
#[derive(Debug)]
struct AppInstanceLock {
    _file: File,
}

impl AppInstanceLock {
    /// Mencoba mengunci file lock secara eksklusif.
    ///
    /// Pada Windows, menggunakan `share_mode(0)` (dwShareMode = 0) sehingga proses kedua
    /// yang mencoba membuka file ini akan langsung ditolak oleh kernel dengan `ERROR_SHARING_VIOLATION`.
    fn try_acquire(lock_path: PathBuf) -> Result<Self, OrthoImportError> {
        if let Some(parent) = lock_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Alasan teknis `let mut file`: `std::io::Write::write_all` pada file lock memerlukan `&mut self`.
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0) // Kunci eksklusif mutlak di level kernel Windows
                .open(&lock_path)
                .map_err(|e| {
                    if e.raw_os_error() == Some(32) {
                        // ERROR_SHARING_VIOLATION (OS error 32): proses lain sedang membuka berkas lock
                        OrthoImportError::AplikasiSudahBerjalan(format!(
                            "Another application instance is already running (exclusive lock '{}' active): {}",
                            lock_path.display(),
                            e
                        ))
                    } else {
                        // Error I/O lain (PermissionDenied, ReadOnly, dsb)
                        eprintln!(
                            "[INSTANCE LOCK] I/O failure opening lock file '{}' (not a sharing violation): {}",
                            lock_path.display(),
                            e
                        );
                        OrthoImportError::InternalError(format!(
                            "Failed to access instance lock file '{}': {}",
                            lock_path.display(),
                            e
                        ))
                    }
                })?;

            // Tulis PID proses saat ini ke file lock
            let pid = std::process::id();
            let _ = file.write_all(format!("PID: {}\n", pid).as_bytes());

            Ok(Self { _file: file })
        }

        #[cfg(not(windows))]
        {
            // Alasan teknis `let mut file`: `std::io::Write::write_all` pada file lock memerlukan `&mut self`.
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)
                .map_err(|e| {
                    eprintln!(
                        "[INSTANCE LOCK] I/O failure opening lock file '{}': {}",
                        lock_path.display(),
                        e
                    );
                    OrthoImportError::InternalError(format!(
                        "Failed to open instance lock file '{}': {}",
                        lock_path.display(),
                        e
                    ))
                })?;

            file.try_lock().map_err(|e| match e {
                std::fs::TryLockError::WouldBlock => {
                    OrthoImportError::AplikasiSudahBerjalan(format!(
                        "Another application instance is already running (advisory flock '{}' active)",
                        lock_path.display()
                    ))
                }
                std::fs::TryLockError::Error(io_err) => {
                    eprintln!(
                        "[INSTANCE LOCK] I/O failure acquiring flock '{}': {}",
                        lock_path.display(),
                        io_err
                    );
                    OrthoImportError::InternalError(format!(
                        "Failed to lock instance lock file '{}': {}",
                        lock_path.display(),
                        io_err
                    ))
                }
            })?;

            let pid = std::process::id();
            let _ = file.write_all(format!("PID: {}\n", pid).as_bytes());

            Ok(Self { _file: file })
        }
    }
}

static GLOBAL_APP_LOCK: OnceLock<Mutex<Option<AppInstanceLock>>> = OnceLock::new();
static IS_PRIMARY_INSTANCE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Memeriksa apakah proses ini adalah instansi primer pemegang write-lock.
pub fn is_primary_instance() -> bool {
    IS_PRIMARY_INSTANCE.load(std::sync::atomic::Ordering::SeqCst)
}

/// Mengatur status instansi primer (berguna untuk pengujian atau override).
fn set_is_primary_instance(val: bool) {
    IS_PRIMARY_INSTANCE.store(val, std::sync::atomic::Ordering::SeqCst);
}

/// Menolak operasi penyimpanan / modifikasi storage jika aplikasi berjalan sebagai instansi sekunder.
pub fn require_primary_instance() -> Result<(), OrthoImportError> {
    if !is_primary_instance() {
        return Err(OrthoImportError::AplikasiSudahBerjalan(
            "Storage modification rejected: application is running as a secondary instance (read-only mode active).".to_string(),
        ));
    }
    Ok(())
}

/// Returns the global static mutex holding the application instance lock.
fn get_lock_holder() -> &'static Mutex<Option<AppInstanceLock>> {
    GLOBAL_APP_LOCK.get_or_init(|| Mutex::new(None))
}

/// Mendapatkan path file kunci instance `map_storage/.app.lock`.
fn get_app_lock_path() -> PathBuf {
    get_storage_root().join(".app.lock")
}

/// Mencoba mengunci instance aplikasi tunggal global.
pub fn acquire_global_instance_lock() -> Result<(), OrthoImportError> {
    // Alasan teknis `let mut holder`: `MutexGuard` memerlukan akses mutable (`DerefMut`) untuk menyimpan lock instance.
    let mut holder = get_lock_holder().lock().map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to lock app instance mutex: {}", e))
    })?;

    if holder.is_some() {
        set_is_primary_instance(true);
        return Ok(()); // Sudah dikunci oleh proses ini
    }

    match AppInstanceLock::try_acquire(get_app_lock_path()) {
        Ok(lock) => {
            *holder = Some(lock);
            set_is_primary_instance(true);
            Ok(())
        }
        Err(e) => {
            set_is_primary_instance(false);
            Err(e)
        }
    }
}
