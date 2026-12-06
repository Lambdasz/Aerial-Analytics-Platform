//! Utilitas umum untuk resolusi direktori penyimpanan biner Modul 03 di luar folder repositori.
//!
//! Seluruh metadata persisten Modul 03 disimpan di database SQLite (`aerial.db`) via Diesel ORM,
//! sedangkan direktori `<app-data-dir>/map_storage` hanya menampung berkas biner citra
//! (`images/{id}/original.*`, `display.*`) dan lock file single-instance (`.app.lock`).

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

static APP_STORAGE_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Menetapkan root penyimpanan biner runtime Modul 03 (dipanggil sekali saat startup ke `<app-data-dir>/map_storage`).
pub fn init_storage_root(path: PathBuf) {
    let _ = fs::create_dir_all(&path);
    let _ = APP_STORAGE_ROOT.set(path);
}

/// Mengembalikan path root penyimpanan biner Modul 03 tanpa pernah membuat folder `map_storage` di root repo.
///
/// Hierarki resolusi:
/// 1. Environment variable `AAP_STORAGE_DIR` (prioritas utama untuk testing / custom).
/// 2. Path yang diinisialisasi via `init_storage_root` (`<app-data-dir>/map_storage`).
/// 3. Fallback direktori temp OS (`<temp_dir>/aerial-analytics-map-storage`).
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

/// Sanitasi string ID atau nama file agar aman digunakan pada filesystem.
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
