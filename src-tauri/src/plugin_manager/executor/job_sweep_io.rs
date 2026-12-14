//! # Domain 3 (Imperative Shell): Plugin Run Folder Location & Sweep
//!
//! Owns where plugin run folders live and removes stale ones. Run folders are
//! created under `<app-data-dir>/plugin_runs/` (set once by [`init_job_root`]
//! in `run()`), not the OS temp folder, so the artifact paths stored with
//! published results survive a reboot or a temp cleaner. Which folders to
//! delete is decided by the pure [`super::job_retention::plan_job_sweep`].

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use super::job_retention::{plan_job_sweep, referenced_job_dirs, JobDirEntry};

static JOB_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Sets the folder new plugin runs are created in. The first call wins.
pub fn init_job_root(path: PathBuf) {
    let _ = std::fs::create_dir_all(&path);
    let _ = JOB_ROOT.set(path);
}

/// Folder new plugin runs are created in: the root set by [`init_job_root`],
/// or the OS temp folder when none was set (tests, headless callers).
pub(crate) fn job_root() -> PathBuf {
    JOB_ROOT.get().cloned().unwrap_or_else(std::env::temp_dir)
}

fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Lists the immediate sub-folders of `root` with their age.
fn list_entries(root: &Path, now: SystemTime) -> Vec<JobDirEntry> {
    let Ok(read_dir) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    read_dir
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some(JobDirEntry {
                path: canonical(&entry.path()),
                age: now.duration_since(modified).unwrap_or(Duration::ZERO),
            })
        })
        .collect()
}

/// Artifact maps of every stored plugin result, or `None` when the database
/// cannot be locked or read. The lock is released before returning.
///
/// # Purity
/// Impure: takes the database mutex and runs a synchronous query.
fn stored_artifacts(db: &Mutex<Connection>) -> Option<Vec<serde_json::Value>> {
    let conn = db.lock().ok()?;
    crate::plugin_manager::result_store::all_artifacts(&conn).ok()
}

/// Deletes run folders under `roots` that are older than `retention` and not
/// referenced by any stored plugin result. Returns how many were removed.
///
/// `roots` normally holds the app-data run folder and the OS temp folder,
/// where runs were written before they moved; only `exec_<date>_…` folders
/// are ever considered.
pub fn sweep_stale_job_dirs(
    db: &Mutex<Connection>,
    roots: &[PathBuf],
    retention: Duration,
) -> usize {
    // Without the references nothing can be deleted safely.
    let Some(artifacts) = stored_artifacts(db) else {
        return 0;
    };
    let referenced: HashSet<PathBuf> = referenced_job_dirs(&artifacts)
        .iter()
        .map(|dir| canonical(dir))
        .collect();

    let now = SystemTime::now();
    // One root per canonical path, so a folder reachable twice is listed once.
    let unique_roots: BTreeMap<PathBuf, &PathBuf> =
        roots.iter().map(|root| (canonical(root), root)).collect();
    let entries: Vec<JobDirEntry> = unique_roots
        .values()
        .flat_map(|root| list_entries(root, now))
        .collect();

    plan_job_sweep(&entries, &referenced, retention)
        .into_iter()
        .filter(|dir| std::fs::remove_dir_all(dir).is_ok())
        .count()
}
