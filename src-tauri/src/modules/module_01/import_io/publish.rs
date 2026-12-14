//! Copy, staging, and collision-safe publication for imported images.
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::super::error::SessionError;
use super::scan::{file_label, hex};
use super::trash::{move_no_clobber, move_no_clobber_with};
use super::COPY_BUFFER_BYTES;
use crate::models::image::{ImportCandidate, ImportError};

/// Returns the file name of a stored image, for suffix-named relocations.
pub(super) fn stored_file_name(path: &Path) -> Result<String, SessionError> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| SessionError::Storage(format!("'{}' has no file name", path.display())))
}

/// Moves one stored image file into `dest_dir`, under the first free
/// `<name> (n)` suffix.
///
/// Used when an image moves to another session: the row may only be updated
/// to the returned path, otherwise deleting the old session could remove a
/// file the new session points at. Rescues nothing — a failed move is
/// reported, never half-done ([`move_no_clobber`] undoes partial moves).
///
/// # Purity
///
/// Impure — moves a file.
///
/// # Errors
///
/// [`SessionError::Storage`] when the destination folder cannot be created or
/// no suffix could be claimed.
pub(crate) fn relocate_image_file(from: &Path, dest_dir: &Path) -> Result<PathBuf, SessionError> {
    let name = stored_file_name(from)?;
    fs::create_dir_all(dest_dir).map_err(|err| {
        SessionError::Storage(format!("could not create '{}': {err}", dest_dir.display()))
    })?;
    for suffix in 1..=MAX_SUFFIX {
        let dest = dest_dir.join(suffixed_name(&name, suffix));
        match move_no_clobber(from, &dest) {
            Ok(()) => return Ok(dest),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(SessionError::Storage(format!(
                    "could not move '{name}': {err}"
                )))
            }
        }
    }
    Err(SessionError::Storage(format!(
        "every name was taken for '{name}'"
    )))
}

/// Copies one stored image file into `dest_dir`, under the first free
/// `<name> (n)` suffix.
///
/// Byte-for-byte: hashes are not recomputed, because the source is already
/// verified library content. A failed copy leaves nothing behind — the
/// staging file is unpublished.
///
/// # Purity
///
/// Impure — copies a file.
///
/// # Errors
///
/// [`SessionError::Storage`] when the destination folder cannot be created,
/// the source cannot be read, or no suffix could be claimed.
pub(crate) fn copy_image_file(from: &Path, dest_dir: &Path) -> Result<PathBuf, SessionError> {
    let name = stored_file_name(from)?;
    fs::create_dir_all(dest_dir).map_err(|err| {
        SessionError::Storage(format!("could not create '{}': {err}", dest_dir.display()))
    })?;
    let mut temp = NamedTempFile::new_in(dest_dir).map_err(|err| {
        SessionError::Storage(format!("could not create a temporary file: {err}"))
    })?;
    let mut source = fs::File::open(from)
        .map_err(|err| SessionError::Storage(format!("could not open '{name}': {err}")))?;
    io::copy(&mut source, &mut temp)
        .map_err(|err| SessionError::Storage(format!("could not copy '{name}': {err}")))?;
    temp.as_file()
        .sync_all()
        .map_err(|err| SessionError::Storage(format!("could not sync '{name}': {err}")))?;
    let mut staged = temp.into_temp_path();
    for suffix in 1..=MAX_SUFFIX {
        let dest = dest_dir.join(suffixed_name(&name, suffix));
        match staged.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => {
                staged = err.path;
            }
            Err(err) => {
                return Err(SessionError::Storage(format!(
                    "could not publish '{name}': {}",
                    err.error
                )))
            }
        }
    }
    Err(SessionError::Storage(format!(
        "every name was taken for '{name}'"
    )))
}

/// `base` with ` (n)` inserted before its extension (`n == 1` is `base`).
pub(super) fn suffixed_name(base: &str, n: u32) -> String {
    if n <= 1 {
        return base.to_string();
    }
    let path = Path::new(base);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    format!("{stem} ({n}){extension}")
}

/// How many suffixes to try before giving up on a destination name.
pub(super) const MAX_SUFFIX: u32 = 10_000;

/// A published copy and the hash and size of its verified bytes.
#[derive(Debug)]
pub(super) struct CopiedFile {
    /// Canonical absolute destination path.
    pub(super) dest: PathBuf,
    /// SHA-256 of the copied bytes, lowercase hex.
    pub(super) content_hash: String,
    /// Number of bytes copied.
    pub(super) file_size: u64,
}

/// A persist failure that still knows whether the other half of a pair made
/// it to disk.
pub(super) struct PairPersistError {
    pub(super) error: ImportError,
    /// The persisted JPEG, when the pair failed after that half landed.
    pub(super) copy: Option<CopiedFile>,
}

/// One read and hash of a source, kept on disk until a free destination is
/// claimed. A suffix collision only retries publication of these bytes.
pub(super) struct StagedCopy {
    path: tempfile::TempPath,
    source_path: String,
    content_hash: String,
    file_size: u64,
}

/// Reads and verifies the source once. The closed staging file owns the
/// verified bytes until publication or cleanup on error.
pub(super) fn stage_source(
    candidate: &ImportCandidate,
    dest_dir: &Path,
) -> Result<StagedCopy, ImportError> {
    let source_path = candidate.source_path.clone();
    let mut temp = NamedTempFile::new_in(dest_dir).map_err(|err| ImportError::CopyFailed {
        path: source_path.clone(),
        reason: format!("could not create a temporary file: {err}"),
    })?;
    let mut source = fs::File::open(&source_path).map_err(|err| ImportError::CopyFailed {
        path: source_path.clone(),
        reason: err.to_string(),
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    let mut file_size = 0u64;
    loop {
        let read = source
            .read(&mut buffer)
            .map_err(|err| ImportError::CopyFailed {
                path: source_path.clone(),
                reason: err.to_string(),
            })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        temp.write_all(&buffer[..read])
            .map_err(|err| ImportError::CopyFailed {
                path: source_path.clone(),
                reason: err.to_string(),
            })?;
        file_size += read as u64;
    }
    temp.as_file()
        .sync_all()
        .map_err(|err| ImportError::CopyFailed {
            path: source_path.clone(),
            reason: err.to_string(),
        })?;
    let content_hash = hex(&hasher.finalize());
    if !content_hash.eq_ignore_ascii_case(&candidate.content_hash.0) {
        return Err(ImportError::CopyFailed {
            path: source_path,
            reason: "file changed while it was being imported".to_string(),
        });
    }
    // Close the descriptor before publication; suffix retries retain this
    // single staged file and never reopen or recopy the source.
    Ok(StagedCopy {
        path: temp.into_temp_path(),
        source_path,
        content_hash,
        file_size,
    })
}

pub(super) enum PublishFailure {
    Occupied(StagedCopy),
    Failed(ImportError),
}

pub(super) fn publish_staged(
    staged: StagedCopy,
    dest: &Path,
) -> Result<CopiedFile, PublishFailure> {
    match staged.path.persist_noclobber(dest) {
        Ok(()) => {
            let dest = dunce::canonicalize(dest).map_err(|err| {
                remove_copy(dest);
                PublishFailure::Failed(ImportError::CopyFailed {
                    path: staged.source_path,
                    reason: err.to_string(),
                })
            })?;
            Ok(CopiedFile {
                dest,
                content_hash: staged.content_hash,
                file_size: staged.file_size,
            })
        }
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => {
            Err(PublishFailure::Occupied(StagedCopy {
                path: err.path,
                ..staged
            }))
        }
        Err(err) => Err(PublishFailure::Failed(ImportError::CopyFailed {
            path: staged.source_path,
            reason: err.error.to_string(),
        })),
    }
}

/// Removes a copy after publication or recording fails.
///
/// Best effort: the caller keeps the original error, and a failed cleanup
/// is logged so an orphaned copy can be investigated.
pub(super) fn remove_copy(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            eprintln!(
                "warning: could not remove a leftover copy ({:?})",
                err.kind()
            );
        }
    }
}

/// Publishes the verified bytes under the first available suffix.
pub(super) fn publish_first_free(
    mut staged: StagedCopy,
    dest_dir: &Path,
    base: &str,
) -> Result<(CopiedFile, u32), ImportError> {
    for suffix in 1..=MAX_SUFFIX {
        let dest = dest_dir.join(suffixed_name(base, suffix));
        match publish_staged(staged, &dest) {
            Ok(copy) => return Ok((copy, suffix)),
            Err(PublishFailure::Occupied(retry)) => staged = retry,
            Err(PublishFailure::Failed(err)) => return Err(err),
        }
    }
    Err(ImportError::DestinationExists {
        path: dest_dir
            .join(suffixed_name(base, MAX_SUFFIX))
            .display()
            .to_string(),
    })
}

pub(super) fn persist_single(
    candidate: &ImportCandidate,
    dest_dir: &Path,
    base: &str,
) -> Result<CopiedFile, ImportError> {
    let staged = stage_source(candidate, dest_dir)?;
    publish_first_free(staged, dest_dir, base).map(|(copy, _)| copy)
}

/// Moves `from` to `to` without replacing a file that appeared in between.
///
/// `rename` replaces its target. `hard_link` fails if the target exists, so
/// a concurrent import that just claimed `to` keeps its file. Where hard
/// links are unsupported (exFAT, SMB, cross-device), the content is copied
/// to an owned staging file and published without replacing an existing destination.
pub(super) fn move_without_replace(from: &Path, to: &Path) -> Result<(), ImportError> {
    move_without_replace_with(from, to, |a, b| fs::hard_link(a, b))
}

/// Publishes a destination without replacing it. A caller can retry a name
/// collision while retaining ownership of the source.
pub(super) fn move_without_replace_with(
    from: &Path,
    to: &Path,
    try_link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), ImportError> {
    move_no_clobber_with(from, to, try_link).map_err(|err| {
        if err.kind() == io::ErrorKind::AlreadyExists {
            ImportError::DestinationExists {
                path: to.display().to_string(),
            }
        } else {
            ImportError::CopyFailed {
                path: file_label(from),
                reason: err.to_string(),
            }
        }
    })
}

/// Copies a JPEG/DNG pair under one shared suffix.
///
/// The two stems must stay equal, or the link between them breaks: if only
/// one of `DJI_0001.JPG`/`DJI_0001.DNG` needs a suffix, both get it. If the
/// DNG's name is claimed between the two copies, the persisted JPEG is moved
/// with [`move_without_replace`] and the DNG follows it.
pub(super) fn persist_pair(
    jpeg: &ImportCandidate,
    dng: &ImportCandidate,
    dest_dir: &Path,
    jpeg_base: &str,
    dng_base: &str,
) -> Result<(CopiedFile, CopiedFile), PairPersistError> {
    let (mut jpeg_copy, mut suffix) = stage_source(jpeg, dest_dir)
        .and_then(|staged| publish_first_free(staged, dest_dir, jpeg_base))
        .map_err(|error| PairPersistError { error, copy: None })?;
    let mut dng_staged = match stage_source(dng, dest_dir) {
        Ok(staged) => staged,
        Err(error) => {
            return Err(PairPersistError {
                error,
                copy: Some(jpeg_copy),
            });
        }
    };
    loop {
        let dest = dest_dir.join(suffixed_name(dng_base, suffix));
        match publish_staged(dng_staged, &dest) {
            Ok(copy) => return Ok((jpeg_copy, copy)),
            Err(PublishFailure::Occupied(retry)) => dng_staged = retry,
            Err(PublishFailure::Failed(error)) => {
                return Err(PairPersistError {
                    error,
                    copy: Some(jpeg_copy),
                })
            }
        }
        loop {
            suffix += 1;
            if suffix > MAX_SUFFIX {
                return Err(PairPersistError {
                    error: ImportError::DestinationExists {
                        path: dest.display().to_string(),
                    },
                    copy: Some(jpeg_copy),
                });
            }
            // The published JPEG already has a canonical parent directory.
            let next = jpeg_copy
                .dest
                .with_file_name(suffixed_name(jpeg_base, suffix));
            match move_without_replace(&jpeg_copy.dest, &next) {
                Ok(()) => {
                    jpeg_copy.dest = next;
                    break;
                }
                Err(ImportError::DestinationExists { .. }) => continue,
                Err(error) => {
                    return Err(PairPersistError {
                        error,
                        copy: Some(jpeg_copy),
                    })
                }
            }
        }
    }
}
