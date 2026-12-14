//! Common utilities for resolving Module 03's binary storage directory outside the repository folder.
//!
//! All persistent Module 03 metadata is stored in the SQLite database (`aerial.db`) via Diesel ORM,
//! while `<app-data-dir>/map_storage` holds only binary image files
//! (`images/{id}/original.*`, `display.*`) and the single-instance lock file (`.app.lock`).

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

static APP_STORAGE_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Sets Module 03's runtime binary storage root (called once at startup with `<app-data-dir>/map_storage`).
pub fn init_storage_root(path: PathBuf) {
    let _ = fs::create_dir_all(&path);
    let _ = APP_STORAGE_ROOT.set(path);
}

/// Returns Module 03's binary storage root path without ever creating a `map_storage` folder in the repo root.
///
/// Resolution hierarchy:
/// 1. `AAP_STORAGE_DIR` environment variable (highest priority for testing / custom setups).
/// 2. Path initialized via `init_storage_root` (`<app-data-dir>/map_storage`).
/// 3. OS temp directory fallback (`<temp_dir>/aerial-analytics-map-storage`).
pub fn get_storage_root() -> PathBuf {
    if let Ok(custom_dir) = std::env::var("AAP_STORAGE_DIR") {
        let path = PathBuf::from(custom_dir);
        let _ = fs::create_dir_all(&path);
        return path;
    }

    if let Some(app_root) = APP_STORAGE_ROOT.get() {
        let _ = fs::create_dir_all(app_root);
        return app_root.clone();
    }

    let fallback = std::env::temp_dir().join("aerial-analytics-map-storage");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

/// Sanitizes an ID string or filename so it is safe to use on the filesystem.
pub fn sanitize_filename(id: &str) -> String {
    let sanitized: String = id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();

    if sanitized.trim().is_empty() {
        format!(
            "item_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        )
    } else {
        sanitized
    }
}
