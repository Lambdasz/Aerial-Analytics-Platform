//! Single-instance file locking logic using `map_storage/.app.lock`.
//!
//! Rust stdlib notes: uses `std::fs::{OpenOptions, File, TryLockError}`,
//! `std::os::windows::fs::OpenOptionsExt` (`share_mode(0)` on Windows), `std::sync::{Mutex,
//! OnceLock, atomic::{AtomicBool, Ordering}}`, and `std::process::id` for writing the lock PID.
//!
//! Structs & Functions:
//! - `AppInstanceLock`: OS/kernel-level exclusive file lock RAII guard to prevent concurrent multi-process writes.
//! - `acquire_global_instance_lock`: Acquires the instance lock when the application first boots.
//! - `is_primary_instance`: Checks whether the current process holds the primary file lock.
//! - `require_primary_instance`: Ensures write operations are only permitted on the primary application instance.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::storage_utils::get_storage_root;

/// Exclusive application instance file lock guard.
/// When this struct is dropped, the OS automatically releases the file lock.
#[derive(Debug)]
struct AppInstanceLock {
    _file: File,
}

impl AppInstanceLock {
    /// Attempts to exclusively lock the lock file.
    ///
    /// On Windows, uses `share_mode(0)` (dwShareMode = 0) so any second process
    /// attempting to open this file is immediately rejected by the kernel with `ERROR_SHARING_VIOLATION`.
    fn try_acquire(lock_path: PathBuf) -> Result<Self, OrthoImportError> {
        if let Some(parent) = lock_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Technical reason for `let mut file`: `std::io::Write::write_all` on the lock file requires `&mut self`.
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0) // Strict exclusive lock at the Windows kernel level
                .open(&lock_path)
                .map_err(|e| {
                    if e.raw_os_error() == Some(32) {
                        // ERROR_SHARING_VIOLATION (OS error 32): another process holds the lock file
                        OrthoImportError::AplikasiSudahBerjalan(format!(
                            "Another application instance is already running (exclusive lock '{}' active): {}",
                            lock_path.display(),
                            e
                        ))
                    } else {
                        // Other I/O errors (PermissionDenied, ReadOnly, etc.)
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

            // Write current process PID to the lock file
            let pid = std::process::id();
            let _ = file.write_all(format!("PID: {}\n", pid).as_bytes());

            Ok(Self { _file: file })
        }

        #[cfg(not(windows))]
        {
            // Technical reason for `let mut file`: `std::io::Write::write_all` on the lock file requires `&mut self`.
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

/// Checks whether this process is the primary instance holding the write lock.
pub fn is_primary_instance() -> bool {
    IS_PRIMARY_INSTANCE.load(std::sync::atomic::Ordering::SeqCst)
}

/// Sets the primary instance status (useful for testing or overrides).
fn set_is_primary_instance(val: bool) {
    IS_PRIMARY_INSTANCE.store(val, std::sync::atomic::Ordering::SeqCst);
}

/// Rejects storage save/modification operations if the app is running as a secondary instance.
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

/// Returns the path of the instance lock file `map_storage/.app.lock`.
fn get_app_lock_path() -> PathBuf {
    get_storage_root().join(".app.lock")
}

/// Attempts to acquire the global single-instance application lock.
pub fn acquire_global_instance_lock() -> Result<(), OrthoImportError> {
    // Technical reason for `let mut holder`: `MutexGuard` requires mutable access (`DerefMut`) to store the instance lock.
    let mut holder = get_lock_holder().lock().map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to lock app instance mutex: {}", e))
    })?;

    if holder.is_some() {
        set_is_primary_instance(true);
        return Ok(()); // Already locked by this process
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
