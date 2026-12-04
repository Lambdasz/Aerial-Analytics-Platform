//! Module 11 — filesystem and clock boundary.
//!
//! # Purity
//!
//! Impure: these are the only Module 11 functions that read the clock or
//! write files. Pure builders receive their output as plain arguments.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};

use super::export_format::build_export_filename;
use super::models::Module11Error;

/// Current time as RFC 3339 UTC with milliseconds. Impure (clock).
pub fn now_iso_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Current time as `YYYYMMDD-HHMMSS` for file names. Impure (clock).
pub fn now_file_stamp() -> String {
    Utc::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Reads a UTF-8 plugin artifact text/JSON file from disk. Impure.
pub fn read_text_file(path: &Path) -> Result<String, Module11Error> {
    fs::read_to_string(path).map_err(|source| Module11Error::Io {
        context: "cannot read plugin artifact file",
        source,
    })
}

/// Creates parent directories when needed and writes `content` to `path`.
/// Returns the written path. Impure.
pub fn write_text_file(path: &Path, content: &str) -> Result<PathBuf, Module11Error> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|source| Module11Error::Io {
            context: "cannot create export dir",
            source,
        })?;
    }
    fs::write(path, content).map_err(|source| Module11Error::Io {
        context: "cannot write export file",
        source,
    })?;
    Ok(path.to_path_buf())
}

/// Creates `dir` when needed and writes `content` to
/// `{dir}/{stem}_{timestamp}.{extension}`. Returns the written path. Impure.
pub fn write_timestamped_file(
    dir: &Path,
    stem: &str,
    extension: &str,
    content: &str,
) -> Result<PathBuf, Module11Error> {
    let path = dir.join(build_export_filename(stem, &now_file_stamp(), extension));
    write_text_file(&path, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_into_a_new_directory() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("exports");
        let path = write_timestamped_file(&dir, "plots", "geojson", "{}").unwrap();
        assert!(path.starts_with(&dir));
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("plots_"));
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
    }
}
