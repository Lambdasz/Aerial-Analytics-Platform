//! Source discovery and content hashing.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use itertools::{Either, Itertools};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::super::image_importer::{classify_file, dest_basename, extension_of};
use super::super::jpeg_integrity::check_jpeg;
use super::COPY_BUFFER_BYTES;
use crate::models::image::{
    ContentHash, ImportCandidate, ImportError, ImportWarning, RejectedFile,
};

/// Bytes needed for the JPEG/DNG magic sniff, matching `detect_format`.
pub(super) const HEADER_BYTES: usize = 16;

/// Hashes picked files or folders into ready-to-plan candidates.
///
/// Nothing is copied here. Duplicates are decided from these hashes before
/// any byte is written into the library, so re-importing a folder does not
/// copy it twice.
///
/// Picked paths are filtered **before** any read: a path that is not a
/// regular file (a folder, a FIFO, a device node) or whose extension is not
/// jpeg/dng is rejected unopened, and a supported extension with a
/// non-matching header is rejected after the first bytes.
pub(super) fn scan_sources(sources: &[String], from_folder: bool) -> ScanResults {
    if from_folder {
        let (files_by_folder, warnings_by_folder): (Vec<_>, Vec<_>) = sources
            .iter()
            .map(|source| {
                let (files, warnings): (Vec<_>, Vec<_>) = collect_image_files(Path::new(source), 1)
                    .into_iter()
                    .partition_map(|entry| match entry {
                        Ok(path) => Either::Left(path),
                        Err(warning) => Either::Right(warning),
                    });
                (files.into_iter().sorted(), warnings)
            })
            .unzip();
        let files = files_by_folder.into_iter().flatten().collect();
        return ScanResults {
            entries: hash_all(files),
            warnings: warnings_by_folder.into_iter().flatten().collect(),
        };
    }

    let (files, rejected): (Vec<_>, Vec<_>) =
        sources
            .iter()
            .partition_map(|source| match picked_image_path(source) {
                Ok(path) => Either::Left(path),
                Err(rejection) => Either::Right(Err(rejection)),
            });
    ScanResults {
        entries: rejected.into_iter().chain(hash_all(files)).collect(),
        warnings: Vec::new(),
    }
}

pub(super) struct ScanResults {
    pub(super) entries: Vec<Result<ImportCandidate, RejectedFile>>,
    pub(super) warnings: Vec<ImportWarning>,
}

fn picked_image_path(source: &str) -> Result<PathBuf, RejectedFile> {
    let path = PathBuf::from(source);
    let reason = match fs::metadata(&path) {
        Ok(metadata) if !metadata.is_file() => ImportError::NotAFile {
            path: source.to_owned(),
        },
        Ok(_) if !is_import_extension(&path) => ImportError::UnsupportedFormat {
            path: source.to_owned(),
            extension: extension_of(&file_name_of(&path)),
        },
        Ok(_) => return Ok(path),
        Err(err) => ImportError::CopyFailed {
            path: source.to_owned(),
            reason: err.to_string(),
        },
    };
    Err(RejectedFile {
        source_path: source.to_owned(),
        reason,
    })
}

/// How many files are hashed at once during a scan.
///
/// Hashing is pure (no database, no writes), so it parallelizes safely; the
/// bound keeps a slow SD-card reader from thrashing on too many interleaved
/// reads, and four open files is far below the 256-descriptor concern.
pub(super) const SCAN_WORKERS: usize = 4;

/// Hashes every file, up to [`SCAN_WORKERS`] at a time, in input order.
///
/// Order is part of the contract: the planner and every test expect results
/// in the same order as `files`.
pub(super) fn hash_all(files: Vec<PathBuf>) -> Vec<Result<ImportCandidate, RejectedFile>> {
    if files.len() < 2 {
        return files.into_iter().map(|path| hash_file(&path)).collect();
    }
    let chunk_size = files.len().div_ceil(SCAN_WORKERS);
    std::thread::scope(|scope| {
        let workers: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || chunk.iter().map(|path| hash_file(path)).collect::<Vec<_>>())
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// The deepest subfolder level a folder import walks.
///
/// Camera cards nest a couple of levels at most (`DCIM/100MEDIA`); the cap
/// keeps picking a huge parent from walking the whole disk, and bounds any
/// symlink cycle.
pub(super) const MAX_FOLDER_DEPTH: usize = 6;

/// Collects importable image files under `dir`, recursively walking subfolders up to 6 levels.
///
/// Hidden entries (names starting with `.`, which covers `.trash`) and symlinked
/// directories are not traversed (preventing loops and runaway traversal). Symlinked
/// image files pointing to regular files are accepted. Unreadable subfolders are skipped
/// without aborting.
fn collect_image_files(dir: &Path, depth: usize) -> Vec<Result<PathBuf, ImportWarning>> {
    let warning = |path: &Path, reason: String| ImportWarning {
        source_path: path.display().to_string(),
        reason,
    };
    if depth > MAX_FOLDER_DEPTH {
        return vec![Err(warning(
            dir,
            format!("folder exceeds scan depth {MAX_FOLDER_DEPTH}"),
        ))];
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            return vec![Err(warning(
                dir,
                format!("cannot scan folder: {}", err.kind()),
            ))]
        }
    };

    entries
        .flat_map(|result| {
            let one = |result| Either::Right(Some(result).into_iter());
            let skip = || Either::Right(None.into_iter());
            let entry = match result {
                Ok(entry) => entry,
                Err(err) => {
                    return one(Err(warning(
                        dir,
                        format!("cannot read folder entry: {}", err.kind()),
                    )))
                }
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                return skip();
            }

            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    Either::Left(collect_image_files(&path, depth + 1).into_iter())
                }
                Ok(kind) if kind.is_file() && is_import_extension(&path) => one(Ok(path)),
                Ok(kind) if kind.is_symlink() && is_import_extension(&path) => {
                    match fs::metadata(&path) {
                        Ok(meta) if meta.is_file() => one(Ok(path)),
                        Err(err) => one(Err(warning(
                            &path,
                            format!("cannot inspect linked file: {}", err.kind()),
                        ))),
                        _ => skip(),
                    }
                }
                Err(err) => one(Err(warning(
                    &path,
                    format!("cannot inspect entry: {}", err.kind()),
                ))),
                _ => skip(),
            }
        })
        .collect()
}

/// A path's file name, or an empty string when it has none.
pub(super) fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A path reduced to its file name, for logs that must not carry a session id.
pub(super) fn file_label(path: &Path) -> String {
    file_name_of(path)
}

/// Whether the path's extension is one this module imports.
pub(super) fn is_import_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "dng")
    )
}

/// Reads one source once, for its header and SHA-256. Does not copy it.
pub(super) fn hash_file(path: &Path) -> Result<ImportCandidate, RejectedFile> {
    let source_path = path.display().to_string();
    let fail = |reason: ImportError| RejectedFile {
        source_path: source_path.clone(),
        reason,
    };
    let io_fail = |err: std::io::Error| {
        fail(ImportError::CopyFailed {
            path: source_path.clone(),
            reason: err.to_string(),
        })
    };

    let mut file = fs::File::open(path).map_err(io_fail)?;
    let mut header = Vec::with_capacity(HEADER_BYTES);
    Read::by_ref(&mut file)
        .take(HEADER_BYTES as u64)
        .read_to_end(&mut header)
        .map_err(io_fail)?;

    let probe = ImportCandidate {
        id: Uuid::new_v4().to_string(),
        source_path: source_path.clone(),
        file_name: file_name_of(path),
        header,
        content_hash: ContentHash(String::new()),
    };
    if dest_basename(&probe.file_name).is_none() {
        return Err(fail(ImportError::InvalidFileName {
            path: source_path.clone(),
        }));
    }
    if let Err(reason) = classify_file(&probe) {
        return Err(fail(reason));
    }

    let mut hasher = Sha256::new();
    if probe.header.starts_with(&[0xFF, 0xD8]) {
        // A JPEG is read whole once: the same bytes feed the hash and the
        // completeness check, which needs the full picture data.
        let mut data = probe.header.clone();
        file.read_to_end(&mut data).map_err(io_fail)?;
        hasher.update(&data);
        if let Err(reason) = check_jpeg(&data) {
            return Err(fail(ImportError::DamagedImage {
                path: source_path.clone(),
                reason,
            }));
        }
    } else {
        // Anything else (DNG raws run to 100 MB) is hashed in chunks.
        hasher.update(&probe.header);
        let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
        loop {
            let read = file.read(&mut buffer).map_err(io_fail)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
    }

    Ok(ImportCandidate {
        content_hash: ContentHash(hex(&hasher.finalize())),
        ..probe
    })
}

/// Lowercase hex encoding of a digest.
pub(super) fn hex(bytes: &[u8]) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|byte| {
            let high = HEX_DIGITS[usize::from(byte >> 4)];
            let low = HEX_DIGITS[usize::from(byte & 0x0f)];
            [char::from(high), char::from(low)]
        })
        .collect()
}
