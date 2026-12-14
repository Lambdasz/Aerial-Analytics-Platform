//! RGB image import (Module 1).
//!
//! `import_images` classifies candidates and identifies project-wide duplicates.
//! None of these functions read the disk. I/O fills [`ImportCandidate`]
//! (header, hash, id) before they run, and applies [`ImportReport`] afterwards.

mod pairing;

use std::collections::HashMap;

use itertools::{Either, Itertools};

pub(crate) use pairing::{find_retroactive_sibling, folding_for_os, pair_raw_siblings};

use crate::models::image::ImageFormat;
use crate::models::image::{
    ContentHash, DuplicateFlag, ImageMetadata, ImportCandidate, ImportError, ImportReport,
    ImportRequest, IncompleteMetadataFlag, RejectedFile, SessionTarget,
};
use crate::modules::module_01::error::MetadataError;
use crate::modules::module_01::metadata_extractor::{detect_format, missing_required_fields};

/// Classifies one candidate by delegating the magic sniff to [`detect_format`].
///
/// # Purity
///
/// Pure. Does not read `source_path`.
///
/// # Errors
///
/// [`ImportError::UnsupportedFormat`] if the extension is missing or not
/// jpeg/jpg/dng. [`ImportError::MagicMismatch`] if the extension is supported
/// but `header` does not match. `path` is `candidate.source_path`.
///
/// Also returns [`ImportError::UnsupportedFormat`] as a defensive fallback if
/// [`detect_format`] returns an `Io`/`MalformedExif`/`MalformedXmp`
/// [`MetadataError`] — variants its own contract says it never produces. In
/// that case `extension` is not necessarily unsupported; the failure is
/// unrelated to the extension check.
pub(crate) fn classify_file(candidate: &ImportCandidate) -> Result<ImageFormat, ImportError> {
    let extension = extension_of(&candidate.file_name);
    match detect_format(&candidate.header, &extension) {
        Ok(format) => Ok(format),
        Err(MetadataError::UnsupportedFormat { extension, .. }) => {
            Err(ImportError::UnsupportedFormat {
                path: candidate.source_path.clone(),
                extension,
            })
        }
        Err(MetadataError::MagicMismatch { .. }) => Err(ImportError::MagicMismatch {
            path: candidate.source_path.clone(),
        }),
        // Defensive fallback: detect_format's documented contract says it never
        // returns these variants, but that contract isn't enforced by the type
        // system. Treat it as an unsupported format rather than panicking.
        Err(
            MetadataError::Io(_)
            | MetadataError::MalformedExif(_)
            | MetadataError::MalformedXmp(_)
            | MetadataError::PreviewUnavailable { .. },
        ) => Err(ImportError::UnsupportedFormat {
            path: candidate.source_path.clone(),
            extension,
        }),
    }
}

/// Basename of a path-style string, splitting on both separators.
fn basename_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Destination file name safe to join onto the session folder.
///
/// Strips directories. Rejects empty names, `.`, and `..` so a raw
/// `file_name` cannot escape the session folder.
pub(crate) fn dest_basename(name: &str) -> Option<&str> {
    let base = basename_of(name);
    if base.is_empty() || base == "." || base == ".." {
        None
    } else {
        Some(base)
    }
}

pub(crate) fn extension_of(file_name: &str) -> String {
    basename_of(file_name)
        .rsplit_once('.')
        .map(|(_, ext)| ext.trim_start_matches('.').to_ascii_lowercase())
        .unwrap_or_default()
}

/// The destination basename for a candidate, or its invalid-name error.
pub(super) fn candidate_basename(candidate: &ImportCandidate) -> Result<&str, ImportError> {
    dest_basename(&candidate.file_name).ok_or_else(|| ImportError::InvalidFileName {
        path: candidate.source_path.clone(),
    })
}

fn validate_candidate(candidate: &ImportCandidate) -> Result<(), ImportError> {
    candidate_basename(candidate)?;
    if candidate.content_hash.0.is_empty() {
        return Err(ImportError::MissingContentHash {
            path: candidate.source_path.clone(),
        });
    }
    classify_file(candidate)?;
    Ok(())
}

/// Composes classification and duplicate checks into an [`ImportReport`].
///
/// Pure. Does not copy files, query SQLite, or touch the clock. `candidates`
/// are already prepared by the I/O layer, and the caller that owns the
/// database connection checks that an `Existing` session id is real — this
/// function has no session list, so it never produces
/// [`ImportError::SessionNotFound`].
///
/// Duplicate scope is the project. Persisted `known` hashes are checked
/// first, then the batch itself: the first claimant of a content (batch
/// order) is its representative and later identical files are duplicates of
/// it.
///
/// Destination names are not decided here: the I/O layer picks the first
/// free name when it persists each staged copy, so two files with the same
/// basename both import (the second as `name (2).ext`) and a race between
/// two imports is resolved at persist time rather than guessed at plan time.
///
/// A candidate with an empty `content_hash` is rejected with
/// [`ImportError::MissingContentHash`], and persisted `known` entries with an
/// empty hash are ignored: an empty hash means the content was never hashed,
/// and treating it as a value would make unrelated files duplicates of each
/// other. Names that yield no basename (empty, `.`, `..`, trailing
/// separator) are rejected with [`ImportError::InvalidFileName`].
///
/// # Errors
///
/// [`ImportError::NoImagesFound`] if `candidates` is empty. A batch where
/// every file is rejected or duplicated is still `Ok` — per-file failures
/// live in `rejected` and `duplicates`, not this `Err`.
pub(crate) fn import_images(
    request: &ImportRequest,
    known: &[(String, ContentHash)],
) -> Result<ImportReport, ImportError> {
    if request.candidates.is_empty() {
        return Err(ImportError::NoImagesFound);
    }
    let session_id = match &request.session {
        SessionTarget::Existing { id } | SessionTarget::New { id, .. } => id.clone(),
    };

    let (valid, rejected): (Vec<_>, Vec<_>) =
        request
            .candidates
            .iter()
            .enumerate()
            .partition_map(|(index, candidate)| match validate_candidate(candidate) {
                Ok(()) => Either::Left((index, candidate)),
                Err(reason) => Either::Right(RejectedFile {
                    source_path: candidate.source_path.clone(),
                    reason,
                }),
            });

    // Stored rows claim hashes first. For a new hash, request order decides
    // which valid candidate owns it. Only that candidate's index is stored.
    let stored_claims = known
        .iter()
        .filter(|(_, hash)| !hash.0.is_empty())
        .map(|(image_id, hash)| (hash.0.as_str(), (image_id.as_str(), None)));
    let batch_claims = valid.iter().map(|(index, candidate)| {
        (
            candidate.content_hash.0.as_str(),
            (candidate.id.as_str(), Some(*index)),
        )
    });
    let first_claims: HashMap<_, _> = stored_claims
        .chain(batch_claims)
        .unique_by(|(hash, _)| *hash)
        .collect();

    let (imported_image_ids, duplicates) = valid.into_iter().partition_map(|(index, candidate)| {
        let (image_id, owner_index) = first_claims[candidate.content_hash.0.as_str()];
        if owner_index == Some(index) {
            Either::Left(candidate.id.clone())
        } else {
            Either::Right(DuplicateFlag {
                source_path: candidate.source_path.clone(),
                existing_image_id: image_id.to_owned(),
                content_hash: candidate.content_hash.clone(),
            })
        }
    });

    Ok(ImportReport {
        session_id,
        imported_image_ids,
        duplicates,
        rejected,
        not_analysis_ready: Vec::new(),
        warnings: Vec::new(),
    })
}

/// Flags successfully imported candidates whose extracted metadata is
/// missing required fields ("incomplete metadata").
///
/// Pure, total (never fails).
///
/// # Composition
///
/// Second phase of the import pipeline, after `import_images`:
///
/// ```text
/// import_images(request, known)
///   -> I/O copies files + extracts metadata per imported id (impure)
///   -> flag_incomplete_metadata(imported_candidates, metadata)
/// ```
///
/// `metadata` maps `ImportCandidate.id` to its extracted [`ImageMetadata`].
/// A candidate with **no entry** was never extracted (the I/O layer skipped
/// it): completeness cannot be judged, so no flag is emitted. This keeps
/// skipped files from being reported as "incomplete metadata". When extraction was attempted but failed
/// (corrupt or unreadable metadata), the I/O layer records
/// [`ImageMetadata::default()`] instead — every required field is then
/// missing, and the candidate is flagged with all of them.
/// Flagged images stay imported; completeness never moves an id out of
/// `imported_image_ids` into `rejected` or `duplicates`.
///
/// # Returns
///
/// One [`IncompleteMetadataFlag`] per imported candidate lacking at least
/// one required field, in the same order as `imported`. Fully described
/// candidates, and candidates with no metadata entry, produce no flag.
pub fn flag_incomplete_metadata(
    imported: &[ImportCandidate],
    metadata: &HashMap<String, ImageMetadata>,
) -> Vec<IncompleteMetadataFlag> {
    imported
        .iter()
        .filter_map(|candidate| {
            let extracted = metadata.get(&candidate.id)?;
            let missing = missing_required_fields(extracted);
            if missing.is_empty() {
                None
            } else {
                Some(IncompleteMetadataFlag {
                    candidate_id: candidate.id.clone(),
                    source_path: candidate.source_path.clone(),
                    missing,
                })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
