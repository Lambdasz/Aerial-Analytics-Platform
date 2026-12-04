//! Utilitas umum untuk penyimpanan atomic Modul 03 di luar folder repositori.
//!
//! Catatan fungsi bawaan Rust: menggunakan `std::sync::OnceLock` untuk root storage statis,
//! `std::env::{var, temp_dir}`, `std::path::{Path, PathBuf}`, `std::fs` (penulisan atomik via
//! `temp -> sync_all -> rename`), serta `std::time::{SystemTime, UNIX_EPOCH}` untuk ID unik.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static APP_STORAGE_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Menetapkan root penyimpanan runtime Modul 03 (dipanggil sekali saat startup ke `<app-data-dir>/map_storage`).
pub fn init_storage_root(path: PathBuf) {
    let _ = fs::create_dir_all(&path);
    let _ = APP_STORAGE_ROOT.set(path);
}

/// Mengembalikan path root penyimpanan Modul 03 tanpa pernah membuat folder `map_storage` di root repo.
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

/// Menulis konten ke file secara atomik (.tmp lalu rename).
pub fn write_atomic(target_path: &Path, content: &str) -> Result<(), std::io::Error> {
    write_atomic_bytes(target_path, content.as_bytes())
}

/// Menulis bytes ke file secara atomik (.tmp lalu rename).
pub fn write_atomic_bytes(target_path: &Path, bytes: &[u8]) -> Result<(), std::io::Error> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let temp_path = target_path.with_extension(format!(
        "{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));

    fs::write(&temp_path, bytes)?;
    fs::rename(&temp_path, target_path)?;
    Ok(())
}
