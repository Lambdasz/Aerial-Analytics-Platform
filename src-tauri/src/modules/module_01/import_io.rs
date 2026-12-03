//! Copy-on-import: the impure half of RGB image import.
//!
//! [`crate::modules::module_01::image_importer::import_images`] decides *what*
//! to import without touching the disk or the database. This module applies
//! that plan: it stages the picked files (one read each, hashed while the
//! temporary copy is written), renames the accepted ones into the app-owned
//! library folder, reads metadata from **the copy**, records the row, and
//! reports per-file failures without aborting the batch.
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

mod publish;
mod scan;
mod trash;

pub(crate) use publish::{copy_image_file, relocate_image_file};
use publish::{persist_pair, persist_single, CopiedFile};
use scan::scan_sources;
pub(crate) use trash::{
    cleanup_orphaned_copies_older_than, discard_image_file, remove_session_files,
    trash_session_folder,
};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;
use uuid::Uuid;

use crate::models::image::{
    DuplicateFlag, ImageFormat, ImageMetadata, ImportCandidate, ImportError, ImportReport,
    ImportRequest, ImportWarning, RejectedFile, SessionTarget,
};
use crate::models::Image;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::payload::ImageMetadata as PluginImageMetadata;

use super::blur_queue;
use super::error::SessionError;
use super::flight_session::{
    get_image, get_session, image_from_metadata, insert_images_and_recalculate,
    known_hashes_for_project, unpaired_images_for_session, ExistingContent,
};
use super::image_importer::{
    classify_file, dest_basename, find_retroactive_sibling, folding_for_os, import_images,
    pair_raw_siblings,
};
use super::metadata_extractor::{extract_with_diagnostic, to_plugin_metadata};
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
    let mut rejected = Vec::new();
    let mut candidates = Vec::new();
    let mut warnings = Vec::new();
    for entry in scan_sources(sources, from_folder, &mut warnings) {
        match entry {
            Ok(candidate) => candidates.push(candidate),
            Err(rejection) => rejected.push(rejection),
        }
    }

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
    let mut report = import_images(&request, &known)?;
    report.warnings = warnings;
    let mut all_rejected = rejected;
    all_rejected.append(&mut report.rejected);
    report.rejected = all_rejected;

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
    let mut report = report;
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
    let pairs = pair_raw_siblings(&request.candidates, folding_for_os());
    let mut partner_of: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for (jpeg_id, dng_id) in &pairs {
        if approved.contains(jpeg_id.as_str()) && approved.contains(dng_id.as_str()) {
            partner_of.insert(jpeg_id, dng_id);
            partner_of.insert(dng_id, jpeg_id);
        }
    }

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
    let mut done = 0usize;
    let mut imported_ids = Vec::new();
    let mut candidate_image_ids = std::collections::HashMap::new();
    let mut not_analysis_ready = Vec::new();
    let mut dest_paths: Vec<PathBuf> = Vec::new();
    // A candidate with no in-batch partner may still have one already in the
    // database, imported separately (the common case: JPEGs added first,
    // the matching DNGs added later). Loaded once per `import_planned` call
    // and consumed as matches are claimed below, so two same-stem candidates
    // in this batch cannot both retroactively claim the same existing row.
    let mut retroactive_candidates = match lock_db(db) {
        Ok(conn) => unpaired_images_for_session(&conn, session_id).unwrap_or_else(|err| {
            eprintln!("warning: retroactive dng/jpeg pairing disabled for this import: {err}");
            Vec::new()
        }),
        Err(err) => {
            eprintln!("warning: retroactive dng/jpeg pairing disabled for this import: {err}");
            Vec::new()
        }
    };
    let folding = folding_for_os();

    for candidate in work {
        let partner = partner_of
            .get(candidate.id.as_str())
            .and_then(|id| candidates.get(id))
            .copied();
        let mut scope = ImportScope {
            db,
            dest_dir,
            session_id,
        };
        let outcomes = match partner {
            Some(partner) => scope.pair(candidate, partner),
            None => {
                let retroactive_sibling = classify_file(candidate).ok().and_then(|format| {
                    find_retroactive_sibling(
                        candidate,
                        format,
                        &request.candidates,
                        &retroactive_candidates,
                        folding,
                    )
                });
                match retroactive_sibling {
                    Some(sibling_id) => {
                        let outcome = scope.link_to_existing(candidate, sibling_id);
                        if matches!(&outcome, CandidateOutcome::Imported(_)) {
                            // Claimed: no later candidate in this batch may
                            // also link to it.
                            retroactive_candidates.retain(|(id, ..)| *id != sibling_id);
                        }
                        vec![outcome]
                    }
                    None => vec![scope.single(candidate)],
                }
            }
        };
        let unit = std::iter::once(candidate)
            .chain(partner)
            .collect::<Vec<_>>();
        for member in unit {
            let outcome = outcomes
                .iter()
                .find(|outcome| outcome.candidate_id() == member.id)
                .expect("every approved candidate has an outcome");
            match outcome {
                CandidateOutcome::Imported(file) => {
                    on_progress(done + 1, total, &file.dest);
                    imported_ids.push(file.image_id.clone());
                    candidate_image_ids.insert(file.candidate_id.clone(), file.image_id.clone());
                    if file.not_analysis_ready {
                        not_analysis_ready.push(file.image_id.clone());
                    }
                    if let Some(warning) = &file.warning {
                        report.warnings.push(warning.clone());
                    }
                    dest_paths.push(PathBuf::from(&file.dest));
                }
                CandidateOutcome::Duplicate { flag, .. } => {
                    on_progress(done + 1, total, &member.source_path);
                    report.duplicates.push(flag.clone());
                }
                CandidateOutcome::Rejected { rejection, .. } => {
                    on_progress(done + 1, total, &member.source_path);
                    report.rejected.push(rejection.clone());
                }
            }
            done += 1;
        }
    }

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

    report.session_id = session_id.to_string();
    report.imported_image_ids = imported_ids;
    report.not_analysis_ready = not_analysis_ready;
    remap_duplicate_ids(&mut report.duplicates, &candidate_image_ids);

    // Warm the list thumbnails off the import path: the copies exist, and the
    // first render of the session should be a cache read, but decoding them
    // must not hold the import open (a full-frame decode on the last file
    // otherwise stalls the final progress step). Detached and best-effort —
    // a failure here only means the list builds the thumbnail lazily.
    let thumbs_dir = thumbs_dir.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || warm_imported_thumbnails(dest_paths, thumbs_dir));
    Ok(report)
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

/// One copied, recorded file.
#[derive(Clone)]
struct ImportedFile {
    candidate_id: String,
    image_id: String,
    dest: String,
    not_analysis_ready: bool,
    warning: Option<ImportWarning>,
}

#[derive(Clone)]
enum CandidateOutcome {
    Imported(ImportedFile),
    Duplicate {
        candidate_id: String,
        flag: DuplicateFlag,
    },
    Rejected {
        candidate_id: String,
        rejection: RejectedFile,
    },
}

impl CandidateOutcome {
    fn candidate_id(&self) -> &str {
        match self {
            Self::Imported(file) => &file.candidate_id,
            Self::Duplicate { candidate_id, .. } | Self::Rejected { candidate_id, .. } => {
                candidate_id
            }
        }
    }
}

/// The basename a staged file should get, or an invalid-name error.
fn base_name_for(candidate: &ImportCandidate) -> Result<String, ImportError> {
    dest_basename(&candidate.file_name)
        .map(str::to_string)
        .ok_or_else(|| ImportError::InvalidFileName {
            path: candidate.source_path.clone(),
        })
}

/// Per-run context for the copy-and-record helpers.
struct ImportScope<'a> {
    db: &'a Mutex<Connection>,
    dest_dir: &'a Path,
    session_id: Uuid,
}

impl ImportScope<'_> {
    /// Copies and records one standalone image.
    fn single(&mut self, candidate: &ImportCandidate) -> CandidateOutcome {
        self.single_with_sibling(candidate, None)
    }

    /// Copies and records `candidate`, retroactively linking it to `sibling`
    /// — an unpaired image already in this session with the matching stem,
    /// found by `image_importer::find_retroactive_sibling` because its
    /// partner was imported in an earlier, separate batch rather than
    /// alongside `candidate`. The new row carries the link from the moment
    /// it is built; `insert_images_and_recalculate` points the existing row
    /// back at it in the same transaction (see `flight_session::link_sibling`).
    fn link_to_existing(&mut self, candidate: &ImportCandidate, sibling: Uuid) -> CandidateOutcome {
        self.single_with_sibling(candidate, Some(sibling))
    }

    /// Copies and records one image, optionally linked to `sibling` — an
    /// already-persisted row from an earlier import (see
    /// [`Self::link_to_existing`]). A linked row is always analysis-ready: a
    /// JPEG already is, and a DNG now stands in for the same effect `pair`
    /// applies to a same-batch pair.
    fn single_with_sibling(
        &mut self,
        candidate: &ImportCandidate,
        sibling: Option<Uuid>,
    ) -> CandidateOutcome {
        let base = match base_name_for(candidate) {
            Ok(base) => base,
            Err(err) => return rejected(candidate, err),
        };
        let format = match classify_file(candidate) {
            Ok(format) => format,
            Err(err) => return rejected(candidate, err),
        };
        let copy = match persist_single(candidate, self.dest_dir, &base) {
            Ok(copy) => copy,
            Err(err) => return rejected(candidate, err),
        };
        let ready = sibling.is_some() || format == ImageFormat::Jpeg;
        self.record_copy(candidate, &copy, format, sibling, ready)
    }

    /// Copies and records a JPEG/DNG stem pair in one insertion.
    ///
    /// The JPEG is inserted first, then the DNG, both linked through
    /// `raw_sibling_id`. If the DNG cannot be persisted, the JPEG is still
    /// imported alone (it is analysis-ready by itself); if the JPEG cannot be
    /// persisted, the DNG is imported alone as not-analysis-ready. A pair
    /// where one half turns out to be a duplicate is treated the same way:
    /// the other half is imported on its own.
    fn pair(&mut self, first: &ImportCandidate, second: &ImportCandidate) -> Vec<CandidateOutcome> {
        let (jpeg, dng) = match classify_file(first) {
            Ok(ImageFormat::Jpeg) => (first, second),
            Ok(ImageFormat::Dng) => (second, first),
            Err(err) => {
                let first_outcome = rejected(first, err);
                let second_outcome = match classify_file(second) {
                    Ok(_) => self.single(second),
                    Err(err) => rejected(second, err),
                };
                return pair_in_request_order(first, second, first_outcome, second_outcome);
            }
        };
        // Defensive: the planner only approves JPEG/DNG candidates, but
        // pairing is name-based, so re-check the partner's classification.
        if classify_file(jpeg) != Ok(ImageFormat::Jpeg)
            || classify_file(dng) != Ok(ImageFormat::Dng)
        {
            let jpeg_outcome = match classify_file(jpeg) {
                Ok(_) => self.single(jpeg),
                Err(err) => rejected(jpeg, err),
            };
            let dng_outcome = match classify_file(dng) {
                Ok(_) => self.single(dng),
                Err(err) => rejected(dng, err),
            };
            return pair_in_request_order(first, second, jpeg_outcome, dng_outcome);
        }

        let jpeg_base = match base_name_for(jpeg) {
            Ok(base) => base,
            Err(err) => {
                return pair_in_request_order(first, second, rejected(jpeg, err), self.single(dng));
            }
        };
        let dng_base = match base_name_for(dng) {
            Ok(base) => base,
            Err(err) => {
                return pair_in_request_order(first, second, self.single(jpeg), rejected(dng, err));
            }
        };

        let (jpeg_copy, dng_copy) =
            match persist_pair(jpeg, dng, self.dest_dir, &jpeg_base, &dng_base) {
                Ok(pair) => pair,
                Err(err) => {
                    // `persist_pair` never leaves a half-persisted pair behind.
                    // If the JPEG landed, import it alone; if it did not, the DNG
                    // can still be imported alone as not-analysis-ready.
                    if let Some(copy) = err.copy {
                        return pair_in_request_order(
                            first,
                            second,
                            self.record_copy(jpeg, &copy, ImageFormat::Jpeg, None, true),
                            rejected(dng, err.error),
                        );
                    }
                    return pair_in_request_order(
                        first,
                        second,
                        rejected(jpeg, err.error),
                        self.single(dng),
                    );
                }
            };

        // Read both copies, then let the DNG fill whatever tags the JPEG lacks
        // (a JPEG's EXIF is often thinner than the raw file's).
        let (mut jpeg_metadata, jpeg_warning) =
            metadata_from_copy(&jpeg_copy.dest, ImageFormat::Jpeg);
        let (dng_metadata, dng_warning) = metadata_from_copy(&dng_copy.dest, ImageFormat::Dng);
        fill_missing(&mut jpeg_metadata, &dng_metadata);

        let jpeg_id = Uuid::new_v4();
        let dng_id = Uuid::new_v4();
        let images = [
            build_image(
                jpeg_id,
                self.session_id,
                StagedFile {
                    copy: &jpeg_copy,
                    candidate: jpeg,
                },
                &jpeg_metadata,
                Some(dng_id),
                true,
            ),
            build_image(
                dng_id,
                self.session_id,
                StagedFile {
                    copy: &dng_copy,
                    candidate: dng,
                },
                &dng_metadata,
                Some(jpeg_id),
                true,
            ),
        ];
        match record_images(self.db, self.session_id, &images) {
            Ok(Recorded::Inserted) => {}
            Ok(Recorded::Duplicate(existing)) => {
                remove_copy(&jpeg_copy.dest);
                remove_copy(&dng_copy.dest);
                let source = if existing.index == 0 { jpeg } else { dng };
                let survivor = if existing.index == 0 { dng } else { jpeg };
                let duplicate = CandidateOutcome::Duplicate {
                    candidate_id: source.id.clone(),
                    flag: DuplicateFlag {
                        source_path: source.source_path.clone(),
                        existing_image_id: existing.existing_image_id.to_string(),
                        content_hash: source.content_hash.clone(),
                    },
                };
                // The other half is unaffected by the duplicate: import it on
                // its own so no content is silently lost.
                let survivor_outcome = self.single(survivor);
                return pair_in_request_order(
                    first,
                    second,
                    if source.id == first.id {
                        duplicate.clone()
                    } else {
                        survivor_outcome.clone()
                    },
                    if source.id == second.id {
                        duplicate
                    } else {
                        survivor_outcome
                    },
                );
            }
            Err(err) => {
                remove_copy(&jpeg_copy.dest);
                remove_copy(&dng_copy.dest);
                return pair_in_request_order(
                    first,
                    second,
                    rejected(
                        first,
                        ImportError::RecordFailed {
                            path: first.source_path.clone(),
                            reason: err.to_string(),
                        },
                    ),
                    rejected(
                        second,
                        ImportError::RecordFailed {
                            path: second.source_path.clone(),
                            reason: err.to_string(),
                        },
                    ),
                );
            }
        }

        pair_in_request_order(
            first,
            second,
            CandidateOutcome::Imported(ImportedFile {
                candidate_id: jpeg.id.clone(),
                image_id: jpeg_id.to_string(),
                dest: jpeg_copy.dest.display().to_string(),
                not_analysis_ready: false,
                warning: jpeg_warning.map(|reason| ImportWarning {
                    source_path: jpeg.source_path.clone(),
                    reason: reason.to_string(),
                }),
            }),
            CandidateOutcome::Imported(ImportedFile {
                candidate_id: dng.id.clone(),
                image_id: dng_id.to_string(),
                dest: dng_copy.dest.display().to_string(),
                not_analysis_ready: false,
                warning: dng_warning.map(|reason| ImportWarning {
                    source_path: dng.source_path.clone(),
                    reason: reason.to_string(),
                }),
            }),
        )
    }

    /// Records an already-persisted JPEG as a standalone image.
    fn record_copy(
        &mut self,
        candidate: &ImportCandidate,
        copy: &CopiedFile,
        format: ImageFormat,
        sibling: Option<Uuid>,
        ready: bool,
    ) -> CandidateOutcome {
        let (metadata, metadata_warning) = metadata_from_copy(&copy.dest, format);
        let image_id = Uuid::new_v4();
        let image = build_image(
            image_id,
            self.session_id,
            StagedFile { copy, candidate },
            &metadata,
            sibling,
            ready,
        );
        match record_images(self.db, self.session_id, std::slice::from_ref(&image)) {
            Ok(Recorded::Inserted) => {}
            Ok(Recorded::Duplicate(existing)) => {
                remove_copy(&copy.dest);
                return CandidateOutcome::Duplicate {
                    candidate_id: candidate.id.clone(),
                    flag: DuplicateFlag {
                        source_path: candidate.source_path.clone(),
                        existing_image_id: existing.existing_image_id.to_string(),
                        content_hash: candidate.content_hash.clone(),
                    },
                };
            }
            Err(err) => {
                remove_copy(&copy.dest);
                return rejected(
                    candidate,
                    ImportError::RecordFailed {
                        path: candidate.source_path.clone(),
                        reason: err.to_string(),
                    },
                );
            }
        }
        CandidateOutcome::Imported(ImportedFile {
            candidate_id: candidate.id.clone(),
            image_id: image_id.to_string(),
            dest: copy.dest.display().to_string(),
            not_analysis_ready: !ready,
            warning: metadata_warning.map(|reason| ImportWarning {
                source_path: candidate.source_path.clone(),
                reason: reason.to_string(),
            }),
        })
    }
}

fn rejected(candidate: &ImportCandidate, reason: ImportError) -> CandidateOutcome {
    CandidateOutcome::Rejected {
        candidate_id: candidate.id.clone(),
        rejection: reject(candidate, reason),
    }
}

fn pair_in_request_order(
    first: &ImportCandidate,
    second: &ImportCandidate,
    first_outcome: CandidateOutcome,
    second_outcome: CandidateOutcome,
) -> Vec<CandidateOutcome> {
    debug_assert!(
        first_outcome.candidate_id() == first.id || first_outcome.candidate_id() == second.id
    );
    debug_assert!(
        second_outcome.candidate_id() == first.id || second_outcome.candidate_id() == second.id
    );
    if first_outcome.candidate_id() == first.id {
        vec![first_outcome, second_outcome]
    } else {
        vec![second_outcome, first_outcome]
    }
}

/// Reads metadata from a copied file.
///
/// A failed extraction is not a failed import: the image is recorded with
/// default (all-`None`) metadata and shows up as "incomplete metadata". The
/// format is set from the classifier, never from the parser, so a JPEG with
/// unreadable tags is still a JPEG.
fn metadata_from_copy(path: &Path, format: ImageFormat) -> (ImageMetadata, Option<&'static str>) {
    match extract_with_diagnostic(path) {
        Ok(result) => result,
        Err(err) => (
            ImageMetadata {
                format: Some(format),
                ..ImageMetadata::default()
            },
            Some(err.code()),
        ),
    }
}

/// Fills every absent optional field of `dst` from `src`.
///
/// Pure, total. Present values are never overwritten, so the JPEG's own tags
/// win and only gaps are filled from the DNG.
fn fill_missing(dst: &mut ImageMetadata, src: &ImageMetadata) {
    fn fill<T: Clone>(dst: &mut Option<T>, src: &Option<T>) {
        if dst.is_none() {
            *dst = src.clone();
        }
    }
    fill(&mut dst.gps_latitude, &src.gps_latitude);
    fill(&mut dst.gps_longitude, &src.gps_longitude);
    fill(&mut dst.gps_altitude_m, &src.gps_altitude_m);
    fill(&mut dst.absolute_altitude_m, &src.absolute_altitude_m);
    fill(&mut dst.date_time_original, &src.date_time_original);
    fill(&mut dst.width, &src.width);
    fill(&mut dst.height, &src.height);
    fill(&mut dst.format, &src.format);
    fill(&mut dst.make, &src.make);
    fill(&mut dst.camera_model_name, &src.camera_model_name);
    fill(&mut dst.exposure_time_s, &src.exposure_time_s);
    fill(&mut dst.f_number, &src.f_number);
    fill(&mut dst.iso, &src.iso);
    fill(&mut dst.focal_length_mm, &src.focal_length_mm);
    fill(&mut dst.focal_length_35mm, &src.focal_length_35mm);
    fill(&mut dst.flash, &src.flash);
    fill(&mut dst.white_balance, &src.white_balance);
    fill(&mut dst.metering_mode, &src.metering_mode);
    fill(&mut dst.exposure_mode, &src.exposure_mode);
    fill(&mut dst.digital_zoom_ratio, &src.digital_zoom_ratio);
    fill(&mut dst.color_space, &src.color_space);
    fill(&mut dst.orientation, &src.orientation);
    fill(&mut dst.relative_altitude_m, &src.relative_altitude_m);
    fill(&mut dst.gimbal_roll_degree, &src.gimbal_roll_degree);
    fill(&mut dst.gimbal_yaw_degree, &src.gimbal_yaw_degree);
    fill(&mut dst.gimbal_pitch_degree, &src.gimbal_pitch_degree);
    fill(&mut dst.flight_roll_degree, &src.flight_roll_degree);
    fill(&mut dst.flight_yaw_degree, &src.flight_yaw_degree);
    fill(&mut dst.flight_pitch_degree, &src.flight_pitch_degree);
    fill(&mut dst.flight_x_speed, &src.flight_x_speed);
    fill(&mut dst.flight_y_speed, &src.flight_y_speed);
    fill(&mut dst.flight_z_speed, &src.flight_z_speed);
}

/// The copy and its originating candidate, bundled since [`build_image`]
/// always needs both together — folding them into one parameter keeps that
/// function's arg count under clippy's `too_many_arguments` threshold
/// without an `#[allow]`.
struct StagedFile<'a> {
    copy: &'a CopiedFile,
    candidate: &'a ImportCandidate,
}

/// Builds the persisted record for one copied file.
///
/// Blur scoring is **not** done here: it decodes the full frame and used to
/// dominate the import. `blur_score` and `is_blurry` both start `None`;
/// the insert queues the row in [`super::blur_queue`], the background
/// task ([`super::blur_task::score_pending`]) fills in the score, and the
/// session-wide [`super::flight_session::reclassify_session_blur`] pass sets
/// `is_blurry` once scores exist.
fn build_image(
    image_id: Uuid,
    session_id: Uuid,
    staged: StagedFile<'_>,
    metadata: &ImageMetadata,
    raw_sibling_id: Option<Uuid>,
    analysis_ready: bool,
) -> Image {
    let mut image = image_from_metadata(
        image_id,
        session_id,
        staged.copy.dest.display().to_string(),
        metadata,
    );
    image.source_path = Some(staged.candidate.source_path.clone());
    image.content_hash = Some(staged.copy.content_hash.clone());
    image.file_size = Some(staged.copy.file_size);
    image.raw_sibling_id = raw_sibling_id;
    image.analysis_ready = Some(analysis_ready);
    image
}

/// Outcome of recording one batch.
enum Recorded {
    /// Every row was inserted.
    Inserted,
    /// A row with the same content already exists; nothing was inserted.
    Duplicate(ExistingContent),
}

/// Inserts the records and recalculates the session range in one transaction.
fn record_images(
    db: &Mutex<Connection>,
    session_id: Uuid,
    images: &[Image],
) -> Result<Recorded, SessionError> {
    let conn = lock_db(db)?;
    match insert_images_and_recalculate(&conn, session_id, images)? {
        None => Ok(Recorded::Inserted),
        Some(existing) => Ok(Recorded::Duplicate(existing)),
    }
}

/// Removes a copy after a failed insert.
///
/// Best effort: the caller reports the database failure, not a cleanup
/// failure, but a copy that could not be deleted is logged — a silently
/// orphaned file is how the library grows without anyone noticing.
fn remove_copy(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            // Log lines must not carry anything derived from the store
            // path — the directories embed ids that would leak session
            // context, and the OS error message names the full path. The
            // failure is described with fixed words only.
            let reason = match err.kind() {
                std::io::ErrorKind::PermissionDenied => "the copy is not writable",
                std::io::ErrorKind::ReadOnlyFilesystem => "the file system is read-only",
                std::io::ErrorKind::StorageFull => "storage is full",
                std::io::ErrorKind::IsADirectory => "the copy is a directory",
                _ => "unexpected filesystem error",
            };
            eprintln!("warning: could not remove a leftover copy: {reason}");
        }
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

/// Rewrites candidate ids in duplicate flags to the ids that were persisted.
///
/// Persisted `existing_image_id`s (from a previous import) are already image
/// ids and pass through untouched.
fn remap_duplicate_ids(
    flags: &mut [crate::models::image::DuplicateFlag],
    image_ids: &std::collections::HashMap<String, String>,
) {
    for flag in flags {
        if let Some(image_id) = image_ids.get(&flag.existing_image_id) {
            flag.existing_image_id = image_id.clone();
        }
    }
}

fn lock_db(db: &Mutex<Connection>) -> Result<MutexGuard<'_, Connection>, SessionError> {
    db.lock()
        .map_err(|err| SessionError::LockPoisoned(err.to_string()))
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
