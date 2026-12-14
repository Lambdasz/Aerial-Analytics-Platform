//! Copy-on-import: the impure half of RGB image import.
//!
//! `crate::modules::module_01::image_importer::import_images` decides *what*
//! to import without touching the disk or the database. This module applies
//! that plan and reports per-file outcomes without aborting the batch.
//! `scan` prepares the inputs, `publish` handles collision-safe copying, and
//! `copy_and_record` applies each approved candidate or JPEG/DNG pair.
//!
//! ```text
//! scan_sources                     (hash only; no copy yet)
//!   -> import_images + known_hashes_for_project  (pure plan)
//!   -> copy approved files         (first free name, one file at a time)
//!   -> metadata from the copy      (JPEG / DNG)
//!   -> one transaction: insert row(s) + recalc session range
//! ```
//!
//! # Why copy
//!
//! A stored image must survive the user moving or deleting the folder they
//! imported from. The row's `file_path` therefore points at the project's
//! copy, never at the original. The source is opened read-only; nothing is
//! moved or modified.
//!
//! # Storage layout
//!
//! ```text
//! <library_root>/projects/<project_id>/sessions/<session_id>/images/<file_name>
//! ```
//!
//! `library_root` is resolved once at startup (see `crate::run`) and lives in
//! `AppState`. `file_path` stores the canonical absolute path of the copy.
//!
//! # Guarantees
//!
//! * A failed copy leaves no file and no row.
//! * A failed insert deletes the copy, so no orphan file remains.
//! * Hashes are computed before any copy. A duplicate is never written.
//!   An approved file is read again while it is copied, and the copy's hash
//!   must still match the plan.
//! * An existing destination is never overwritten
//!   ([`ImportError::DestinationExists`]).
//! * A destination name that is already taken is imported under the first
//!   free ` (n)` suffix instead of being skipped: drone cameras reuse
//!   `DJI_0001.JPG` across flights. A JPEG/DNG pair shares one suffix, and a
//!   name claimed by a concurrent import is retried rather than failed.
//! * Duplicate detection is re-checked inside the insert transaction, so two
//!   imports running at once cannot store the same bytes twice.
//! * One bad file never aborts the rest of the batch.
//! * Picked paths that are not regular files, or whose extension is not
//!   jpeg/dng, are rejected without being opened: importing a FIFO, a device
//!   node, or a huge video never reads it.
//!
//! # DNG handling
//!
//! No DNG is decoded or converted. A `.dng` with a same-stem `.jpg`/`.jpeg`
//! is recorded as a second row linked through `raw_sibling_id`; the JPEG is
//! its analysis input. A DNG with no JPEG is still imported, but
//! `analysis_ready = 0` and its id is listed in
//! [`ImportReport::not_analysis_ready`](crate::models::image::ImportReport::not_analysis_ready),
//! because Module 1 cannot hand raw pixels to a plugin.

mod copy_and_record;
mod publish;
mod scan;
mod trash;

use copy_and_record::{CandidateOutcome, ImportScope};
pub(crate) use publish::{copy_image_file, relocate_image_file};
use scan::scan_sources;
pub(crate) use trash::{
    cleanup_orphaned_copies_older_than, discard_image_file, remove_session_files,
    trash_session_folder,
};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use itertools::{Either, Itertools};
use rusqlite::Connection;
use uuid::Uuid;

use crate::models::image::{
    DuplicateFlag, ImageFormat, ImageMetadata, ImportCandidate, ImportError, ImportReport,
    ImportRequest, RejectedFile, SessionTarget,
};
use crate::models::Image;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::payload::ImageMetadata as PluginImageMetadata;

use super::blur_queue;
use super::drone_profile_store::load_prepared_profiles;
use super::error::SessionError;
use super::flight_session::{
    get_image, get_session, known_hashes_for_project, unpaired_images_for_session,
};
use super::image_importer::{
    classify_file, find_retroactive_sibling, folding_for_os, import_images, pair_raw_siblings,
};
use super::lock_db;
use super::metadata_extractor::to_plugin_metadata;
use super::thumbnail;

/// Read/write chunk size for hashing and copying.
const COPY_BUFFER_BYTES: usize = 64 * 1024;

/// Why a whole import run failed (as opposed to one file inside it).
///
/// Per-file problems live in [`ImportReport::rejected`]; this type is only
/// for failures that stop the run before or between files (session lookup,
/// planner rejection, a poisoned database lock).
#[derive(Debug)]
pub(crate) enum ImportFailure {
    /// The plan itself was rejected (e.g. no candidates, unknown session).
    Import(ImportError),
    /// A database or storage operation failed.
    Session(SessionError),
}

impl From<ImportError> for ImportFailure {
    fn from(err: ImportError) -> Self {
        Self::Import(err)
    }
}

impl From<SessionError> for ImportFailure {
    fn from(err: SessionError) -> Self {
        Self::Session(err)
    }
}

impl From<ImportFailure> for CommandError {
    fn from(err: ImportFailure) -> Self {
        match err {
            ImportFailure::Import(err) => CommandError {
                code: err.code().to_string(),
                message: err.to_string(),
            },
            ImportFailure::Session(err) => CommandError {
                code: err.code().to_string(),
                message: err.to_string(),
            },
        }
    }
}

/// The folder a session's copied images live in.
///
/// Pure, total (never fails). `library_root`, `project_id`, and `session_id`
/// are joined as path components; ids are UUID strings produced by this
/// crate, so they cannot climb out of the root.
pub(crate) fn session_images_dir(
    library_root: &Path,
    project_id: &str,
    session_id: &str,
) -> PathBuf {
    library_root
        .join("projects")
        .join(project_id)
        .join("sessions")
        .join(session_id)
        .join("images")
}

/// True when `path` is a file the app itself placed under
/// `<library_root>/projects`.
///
/// Both sides are resolved before comparing: a library root that reaches the
/// file through a symlink (macOS temp folders do) must not make an
/// app-owned copy look like the user's original file.
///
/// # Purity
///
/// Impure — canonicalizing touches the file system.
pub(crate) fn is_library_copy(library_root: &Path, path: &Path) -> bool {
    let projects = library_root.join("projects");
    let resolved_projects = projects.canonicalize().unwrap_or_else(|_| projects.clone());
    if let Ok(resolved) = path.canonicalize() {
        return resolved.starts_with(&resolved_projects);
    }
    // The file may already be gone: fall back to text, accepting both the
    // resolved and the unresolved form of the library.
    path.starts_with(&projects) || path.starts_with(&resolved_projects)
}

/// Runs one copy-on-import over picked files or a picked folder.
///
/// # Arguments
///
/// * `db` — shared SQLite connection. The lock is taken only for the hash
///   query and for the insert transaction; staging and recording run with the
///   lock released.
/// * `library_root` — app-owned image library. The session folder below it is
///   created on demand, and each copy's list thumbnail is warmed on a
///   background thread into its `.thumbs` cache.
/// * `session_id` — destination session; must exist.
/// * `sources` — absolute paths of picked files, or folders when
///   `from_folder` is `true`.
/// * `from_folder` — scan each source folder (recursively, into
///   subdirectories) for `.jpg`/`.jpeg`/`.dng` instead of treating sources as
///   files.
/// * `on_progress` — called after each approved candidate with
///   `(done, total, destination_path_or_source_path)`.
///
/// # Purity
///
/// Impure — reads and writes the filesystem and the database.
///
/// # Errors
///
/// [`ImportFailure::Import`] when the request has no importable candidates
/// ([`ImportError::NoImagesFound`]) or the session is unknown. Individual
/// files that cannot be staged, copied, or recorded are reported in the
/// result's `rejected` list, not as an error.
pub(crate) fn run_import(
    db: &Mutex<Connection>,
    library_root: &Path,
    session_id: Uuid,
    sources: &[String],
    from_folder: bool,
    mut on_progress: impl FnMut(usize, usize, &str),
) -> Result<ImportReport, ImportFailure> {
    let session = {
        let conn = lock_db(db)?;
        get_session(&conn, session_id)?
    };
    let dest_dir = session_images_dir(
        library_root,
        &session.project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).map_err(|err| {
        SessionError::Storage(format!("could not create '{}': {err}", dest_dir.display()))
    })?;

    // Hash first, copy later. A re-import of a folder already in the project
    // must not write a temporary copy of every duplicate before throwing it
    // away, and holding one open file per image blows the macOS default of
    // 256 file descriptors.
    let scan = scan_sources(sources, from_folder);
    let warnings = scan.warnings;
    let (candidates, rejected): (Vec<_>, Vec<_>) =
        scan.entries.into_iter().partition_map(|entry| match entry {
            Ok(candidate) => Either::Left(candidate),
            Err(rejection) => Either::Right(rejection),
        });

    if candidates.is_empty() && (!warnings.is_empty() || !rejected.is_empty()) {
        return Ok(ImportReport {
            session_id: session_id.to_string(),
            rejected,
            warnings,
            ..ImportReport::default()
        });
    }

    let request = ImportRequest {
        from_folder,
        session: SessionTarget::Existing {
            id: session_id.to_string(),
        },
        candidates,
    };
    let known = {
        let conn = lock_db(db)?;
        known_hashes_for_project(&conn, session.project_id)?
    };
    let planned = import_images(&request, &known)?;
    let report = ImportReport {
        warnings,
        rejected: rejected.into_iter().chain(planned.rejected).collect(),
        ..planned
    };

    // Thumbnails for the copies land in the same cache the list view reads,
    // so the first render of the session is a few-kilobyte read per file.
    let thumbs_dir = library_root.join(".thumbs");

    import_planned(
        db,
        &thumbs_dir,
        &dest_dir,
        session_id,
        &request,
        report,
        &mut on_progress,
    )
}

/// Copies and records every candidate the plan approved.
///
/// Splits the result back into [`ImportReport`] fields: image ids become the
/// persisted ids (not candidate ids), persist and record failures become
/// `rejected`, a race-detected duplicate becomes a `duplicates` entry, and
/// unpaired DNGs are collected in `not_analysis_ready`. After a successful
/// batch, the copies' list thumbnails are warmed into `thumbs_dir` on a
/// detached thread, so decoding them never holds the import open. Blur
/// scores are not computed here; every inserted row is queued for the
/// background task instead, inside the insert transaction
/// ([`super::flight_session::insert_images_and_recalculate`]).
fn import_planned(
    db: &Mutex<Connection>,
    thumbs_dir: &Path,
    dest_dir: &Path,
    session_id: Uuid,
    request: &ImportRequest,
    report: ImportReport,
    on_progress: &mut impl FnMut(usize, usize, &str),
) -> Result<ImportReport, ImportFailure> {
    let candidates: std::collections::HashMap<&str, &ImportCandidate> = request
        .candidates
        .iter()
        .map(|candidate| (candidate.id.as_str(), candidate))
        .collect();
    let approved: std::collections::HashSet<&str> = report
        .imported_image_ids
        .iter()
        .map(String::as_str)
        .collect();
    let folding = folding_for_os();
    let pairs = pair_raw_siblings(&request.candidates, folding);
    let partner_of: std::collections::HashMap<_, _> = pairs
        .iter()
        .map(|(jpeg_id, dng_id)| (jpeg_id.as_str(), dng_id.as_str()))
        .filter(|(jpeg_id, dng_id)| approved.contains(jpeg_id) && approved.contains(dng_id))
        .flat_map(|(jpeg_id, dng_id)| [(jpeg_id, dng_id), (dng_id, jpeg_id)])
        .collect();

    let work: Vec<&ImportCandidate> = report
        .imported_image_ids
        .iter()
        .filter_map(|id| candidates.get(id.as_str()).copied())
        // A paired DNG is imported together with its JPEG when that JPEG is
        // reached; skip its standalone turn so the pair shares one insertion.
        .filter(|candidate| {
            let is_dng = matches!(classify_file(candidate), Ok(ImageFormat::Dng));
            let paired_dng = is_dng
                && partner_of
                    .get(candidate.id.as_str())
                    .and_then(|id| candidates.get(id))
                    .is_some_and(|partner| matches!(classify_file(partner), Ok(ImageFormat::Jpeg)));
            !paired_dng
        })
        .collect();

    let total = report.imported_image_ids.len();
    // A stored sibling can match only a candidate with the same folded stem
    // and the opposite format. The matcher skips ambiguous stems in the batch,
    // so a stored sibling can have at most one claimant.
    let retroactive_candidates = lock_db(db)
        .and_then(|conn| unpaired_images_for_session(&conn, session_id))
        .unwrap_or_else(|err| {
            eprintln!("warning: retroactive dng/jpeg pairing disabled for this import: {err}");
            Vec::new()
        });
    // Drone recipes are read once per import. Best-effort: without them the
    // import behaves as it did before profiles existed.
    let profiles = match lock_db(db) {
        Ok(conn) => load_prepared_profiles(&conn),
        Err(err) => {
            eprintln!("warning: drone profiles not applied to this import: {err}");
            Vec::new()
        }
    };

    let scope = ImportScope::new(db, dest_dir, session_id, &profiles);

    let outcomes = work.into_iter().flat_map(|candidate| {
        let partner = partner_of
            .get(candidate.id.as_str())
            .and_then(|id| candidates.get(id))
            .copied();
        let outcomes = match partner {
            Some(partner) => scope.pair(candidate, partner),
            None => {
                let sibling = classify_file(candidate).ok().and_then(|format| {
                    find_retroactive_sibling(
                        candidate,
                        format,
                        &request.candidates,
                        &retroactive_candidates,
                        folding,
                    )
                });
                let outcome = match sibling {
                    Some(id) => scope.link_to_existing(candidate, id),
                    None => scope.single(candidate),
                };
                vec![outcome]
            }
        };
        std::iter::once(candidate).chain(partner).zip(outcomes)
    });

    let (imported, skipped): (Vec<_>, Vec<_>) =
        outcomes
            .enumerate()
            .partition_map(|(index, (candidate, outcome))| {
                debug_assert_eq!(outcome.candidate_id(), candidate.id);
                let progress_path = match &outcome {
                    CandidateOutcome::Imported(file) => &file.dest,
                    _ => &candidate.source_path,
                };
                on_progress(index + 1, total, progress_path);
                match outcome {
                    CandidateOutcome::Imported(file) => Either::Left(file),
                    CandidateOutcome::Duplicate { flag, .. } => Either::Right(Either::Left(flag)),
                    CandidateOutcome::Rejected { rejection, .. } => {
                        Either::Right(Either::Right(rejection))
                    }
                }
            });

    // Imported rows queue finalization inside their insert transaction. Try
    // the pass now so healthy imports immediately expose mirrored scores;
    // failures leave the durable marker for startup or explicit retry.
    match lock_db(db) {
        Ok(conn) => match blur_queue::finalization_pending(&conn, session_id) {
            Ok(true) => {
                if let Err(err) = blur_queue::finalize_session(&conn, session_id) {
                    eprintln!("warning: could not finalize session blur state: {err}");
                }
            }
            Ok(false) => {}
            Err(err) => eprintln!("warning: could not inspect blur finalization: {err}"),
        },
        Err(_) => eprintln!("warning: could not finalize session blur state: db lock"),
    }

    let candidate_image_ids: std::collections::HashMap<_, _> = imported
        .iter()
        .map(|file| (file.candidate_id.as_str(), file.image_id.as_str()))
        .collect();
    let (duplicates, rejected): (Vec<_>, Vec<_>) =
        skipped.into_iter().partition_map(std::convert::identity);
    let duplicates = report
        .duplicates
        .into_iter()
        .chain(duplicates)
        .map(|flag| remap_duplicate_id(flag, &candidate_image_ids))
        .collect();
    let rejected = report.rejected.into_iter().chain(rejected).collect();
    let imported_image_ids = imported.iter().map(|file| file.image_id.clone()).collect();
    let not_analysis_ready = imported
        .iter()
        .filter(|file| file.not_analysis_ready)
        .map(|file| file.image_id.clone())
        .collect();
    let dest_paths = imported
        .iter()
        .map(|file| PathBuf::from(&file.dest))
        .collect();
    let warnings = report
        .warnings
        .into_iter()
        .chain(imported.into_iter().filter_map(|file| file.warning))
        .collect();

    // Warm the list thumbnails off the import path: the copies exist, and the
    // first render of the session should be a cache read, but decoding them
    // must not hold the import open (a full-frame decode on the last file
    // otherwise stalls the final progress step). Detached and best-effort —
    // a failure here only means the list builds the thumbnail lazily.
    let thumbs_dir = thumbs_dir.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || warm_imported_thumbnails(dest_paths, thumbs_dir));
    Ok(ImportReport {
        session_id: session_id.to_string(),
        imported_image_ids,
        duplicates,
        rejected,
        warnings,
        not_analysis_ready,
    })
}

/// Warms every destination's thumbnail into `thumbs_dir`, best-effort.
///
/// Runs on the detached thread [`import_planned`] starts after a successful
/// batch. Kept as its own function so the worker can be tested without the
/// scheduling race of an actual thread.
fn warm_imported_thumbnails(dest_paths: Vec<PathBuf>, thumbs_dir: PathBuf) {
    for dest in &dest_paths {
        thumbnail::warm_thumbnail(dest, &thumbs_dir);
    }
}

/// Minimum age before an unreferenced file is treated as an orphan.
///
/// A copy exists for a moment before its row is committed, and a second app
/// instance may be importing into the same library. Leaving recent files
/// alone keeps the sweep from deleting another process's work in progress.
pub(crate) const ORPHAN_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

fn reject(candidate: &ImportCandidate, reason: ImportError) -> RejectedFile {
    RejectedFile {
        source_path: candidate.source_path.clone(),
        reason,
    }
}

/// Replaces a batch candidate ID with its persisted image ID when available.
fn remap_duplicate_id(
    flag: DuplicateFlag,
    image_ids: &std::collections::HashMap<&str, &str>,
) -> DuplicateFlag {
    match image_ids.get(flag.existing_image_id.as_str()) {
        Some(image_id) => DuplicateFlag {
            existing_image_id: (*image_id).to_owned(),
            ..flag
        },
        None => flag,
    }
}

/// Builds the plugin pre-flight projection for a stored image.
///
/// Pure helper on top of the stored record: no disk read, no re-extraction.
pub(crate) fn plugin_projection(image: &Image) -> PluginImageMetadata {
    let metadata = ImageMetadata {
        gps_latitude: image.location_lat,
        gps_longitude: image.location_lon,
        gps_altitude_m: image.gps_altitude_m,
        date_time_original: image.captured_at,
        width: image.width,
        height: image.height,
        format: image.format.as_deref().and_then(ImageFormat::from_db),
        make: image.make.clone(),
        camera_model_name: image.camera_model.clone(),
        ..ImageMetadata::default()
    };
    to_plugin_metadata(&metadata, Path::new(&image.file_path))
}

/// Resolves the analysis input for a stored image.
///
/// A JPEG (or a migrated row that predates `analysis_ready`) is its own
/// input. A DNG uses its same-stem JPEG when one is linked; a DNG with no
/// sibling has no analysis input, because Module 1 does not decode raw
/// pixels — it reports [`ImportError::NotAnalysisReady`] instead of handing a
/// plugin a file it cannot read.
///
/// # Purity
///
/// Impure — reads the image row(s).
pub(crate) fn analysis_input(
    conn: &Connection,
    image_id: Uuid,
) -> Result<PluginImageMetadata, ImportFailure> {
    let image = get_image(conn, image_id)?;
    match (
        image.format.as_deref().and_then(ImageFormat::from_db),
        image.raw_sibling_id,
    ) {
        (Some(ImageFormat::Dng), Some(sibling_id)) => match get_image(conn, sibling_id) {
            Ok(sibling) => Ok(plugin_projection(&sibling)),
            // A dangling sibling means the JPEG is gone; the DNG is just as
            // unusable as one that never had a sibling. Reporting
            // `IMAGE_NOT_FOUND` would name an id the caller never passed.
            Err(SessionError::ImageNotFound { .. }) => Err(ImportError::NotAnalysisReady {
                image_id: image_id.to_string(),
            }
            .into()),
            Err(err) => Err(err.into()),
        },
        (Some(ImageFormat::Dng), None) => Err(ImportError::NotAnalysisReady {
            image_id: image_id.to_string(),
        }
        .into()),
        _ if image.analysis_ready == Some(false) => Err(ImportError::NotAnalysisReady {
            image_id: image_id.to_string(),
        }
        .into()),
        _ => Ok(plugin_projection(&image)),
    }
}

#[cfg(test)]
mod tests;
