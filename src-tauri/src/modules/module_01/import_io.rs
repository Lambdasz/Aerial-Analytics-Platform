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

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use uuid::Uuid;

use crate::models::image::{
    ContentHash, DuplicateFlag, ImageFormat, ImageMetadata, ImportCandidate, ImportError,
    ImportReport, ImportRequest, ImportWarning, RejectedFile, SessionTarget,
};
use crate::models::Image;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::payload::ImageMetadata as PluginImageMetadata;

use super::blur_detection;
use super::blur_queue;
use super::error::SessionError;
use super::flight_session::{
    get_image, get_session, image_from_metadata, insert_images_and_recalculate,
    known_hashes_for_project, reclassify_session_blur, unpaired_images_for_session,
    ExistingContent,
};
use super::image_importer::{
    classify_file, dest_basename, extension_of, find_retroactive_sibling, folding_for_os,
    import_images, pair_raw_siblings,
};
use super::metadata_extractor::{extract_with_diagnostic, to_plugin_metadata};
use super::thumbnail;

/// Read/write chunk size for hashing and copying.
const COPY_BUFFER_BYTES: usize = 64 * 1024;

/// Bytes needed for the JPEG/DNG magic sniff, matching `detect_format`.
const HEADER_BYTES: usize = 16;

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

/// Returns the file name of a stored image, for suffix-named relocations.
fn stored_file_name(path: &Path) -> Result<String, SessionError> {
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

/// Deletes one stored image file from the library.
///
/// A failed direct removal rescues the file into a fresh `.trash` batch
/// instead (the user can still undo); `Err(())` only when even that fails,
/// which the caller reports as copies left on disk.
///
/// # Purity
///
/// Impure — removes or moves a file.
pub(crate) fn discard_image_file(library_root: &Path, path: &Path) -> Result<(), ()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => {
            let batch = new_trash_batch(library_root);
            trash_orphan(path, library_root, &batch).map_err(|_| ())
        }
    }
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

    // Mirror blur scores onto any DNG freshly linked above (retroactively or
    // as part of a same-batch pair) whose sibling already has a score — a
    // sibling imported in an earlier run may already be fully scored, and
    // without this the mirrored score would otherwise wait for some future,
    // unrelated import to trigger a scoring pass for this session. Then
    // re-derive the session's `is_blurry` flags from the scores stored so
    // far: new rows are still unscored (the background task scores them and
    // runs this pass again), but earlier imports into the same session may
    // already have scores, and the flags must not depend on import order.
    // Failures here are logged, not propagated: the import itself already
    // succeeded.
    match lock_db(db) {
        Ok(conn) => {
            if let Err(err) = blur_queue::copy_paired_dng_scores(&conn, session_id) {
                eprintln!("warning: could not copy paired dng blur scores: {err}");
            }
            if let Err(err) =
                reclassify_session_blur(&conn, session_id, blur_detection::classify_with_stats)
            {
                eprintln!("warning: could not reclassify session blur flags: {err}");
            }
        }
        Err(_) => eprintln!("warning: could not reclassify session blur flags: db lock"),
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

/// `base` with ` (n)` inserted before its extension (`n == 1` is `base`).
fn suffixed_name(base: &str, n: u32) -> String {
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
const MAX_SUFFIX: u32 = 10_000;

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

/// One verified copy of a source file.
#[derive(Debug)]
struct CopiedFile {
    /// Canonical absolute destination path.
    dest: PathBuf,
    /// SHA-256 of the copied bytes, lowercase hex.
    content_hash: String,
    /// Number of bytes copied.
    file_size: u64,
}

/// A persist failure that still knows whether the other half of a pair made
/// it to disk.
struct PairPersistError {
    error: ImportError,
    /// The persisted JPEG, when the pair failed after that half landed.
    copy: Option<CopiedFile>,
}

/// One read and hash of a source, kept on disk until a free destination is
/// claimed. A suffix collision only retries publication of these bytes.
struct StagedCopy {
    path: tempfile::TempPath,
    source_path: String,
    content_hash: String,
    file_size: u64,
}

/// Reads and verifies the source once. The closed staging file owns the
/// verified bytes until publication or cleanup on error.
fn stage_source(candidate: &ImportCandidate, dest_dir: &Path) -> Result<StagedCopy, ImportError> {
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

enum PublishFailure {
    Occupied(StagedCopy),
    Failed(ImportError),
}

fn publish_staged(staged: StagedCopy, dest: &Path) -> Result<CopiedFile, PublishFailure> {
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

/// Publishes the verified bytes under the first available suffix.
fn publish_first_free(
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

fn persist_single(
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
fn move_without_replace(from: &Path, to: &Path) -> Result<(), ImportError> {
    move_without_replace_with(from, to, |a, b| fs::hard_link(a, b))
}

/// Publishes a destination without replacing it. A caller can retry a name
/// collision while retaining ownership of the source.
fn move_without_replace_with(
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
fn persist_pair(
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

/// Removes a session's copied images and prunes now-empty library folders.
///
/// Called after the session's rows are deleted (the database layer never
/// touches the disk). Pruning stops at `library_root`: a folder that still
/// holds another session's files is left alone.
///
/// # Returns
///
/// `true` when the session folder is gone (including "was already absent"),
/// `false` when it could not be removed; the failure is logged.
pub(crate) fn remove_session_files(
    library_root: &Path,
    project_id: &str,
    session_id: &str,
) -> bool {
    let images = session_images_dir(library_root, project_id, session_id);
    if let Err(err) = fs::remove_dir_all(&images) {
        if err.kind() == std::io::ErrorKind::NotFound {
            return true;
        }
        eprintln!("warning: could not remove session image folder: {err}");
        return false;
    }
    // images -> session -> sessions -> project, each removable only if empty.
    for ancestor in images.ancestors().skip(1).take(4) {
        if ancestor == library_root || !ancestor.starts_with(library_root) {
            break;
        }
        if fs::remove_dir(ancestor).is_err() {
            break;
        }
    }
    true
}

/// Minimum age before an unreferenced file is treated as an orphan.
///
/// A copy exists for a moment before its row is committed, and a second app
/// instance may be importing into the same library. Leaving recent files
/// alone keeps the sweep from deleting another process's work in progress.
pub(crate) const ORPHAN_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Moves copied files that no `image` row references into `.trash/`.
///
/// `referenced` is the absolute copy paths already read from the database, and
/// `known_scopes` is `(project_id, session_id)` pairs of sessions currently in
/// SQLite. The caller loads them and drops the database lock before calling
/// this, so a long sweep does not block session commands.
///
/// # Safety guarantees
///
/// * Only files inside `projects/<p>/sessions/<s>/images/` belonging to a
///   session in `known_scopes` are inspected. Sessions belonging to another
///   database or an older backup are never touched.
/// * Unreferenced files are moved to `<library_root>/.trash/` rather than
///   permanently deleted, so a restored backup or misconfigured path never
///   causes permanent data loss.
/// * If the database has no image rows while known sessions still have files
///   on disk, the sweep skips itself.
/// * Empty directory pruning is restricted strictly to known session paths
///   under `projects/` and never touches arbitrary folders under the library root.
///
/// # Returns
///
/// Number of files moved to trash. `0` when the sweep was skipped.
pub(crate) fn cleanup_orphaned_copies_older_than(
    referenced: &[String],
    known_scopes: &std::collections::HashSet<(String, String)>,
    library_root: &Path,
    min_age: std::time::Duration,
) -> usize {
    if !library_root.is_dir() {
        return 0;
    }
    let now = std::time::SystemTime::now();
    purge_old_trash_batches(library_root, now);
    let referenced: std::collections::HashSet<String> = referenced
        .iter()
        .map(|path| normalize_path(Path::new(path)))
        .collect();
    let candidates = library_image_files(library_root, known_scopes);
    if referenced.is_empty() && !candidates.is_empty() {
        eprintln!(
            "warning: skipped the library sweep: the database has no image rows, \
             so unreferenced files were left in place"
        );
        return 0;
    }

    let mut moved = 0usize;
    let mut moved_scopes = std::collections::HashSet::new();
    // One batch folder per sweep: every file this sweep removes lands in the
    // same folder, so it can be restored wholesale. The folder is created
    // lazily by the first move; a sweep that moves nothing leaves no `.trash`.
    let batch = new_trash_batch(library_root);
    for path in &candidates {
        if referenced.contains(&normalize_path(path)) {
            continue;
        }
        let Ok(metadata) = fs::metadata(path) else {
            continue;
        };
        let old_enough = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= min_age);
        if !old_enough {
            continue;
        }
        match trash_orphan(path, library_root, &batch) {
            Ok(()) => {
                moved += 1;
                if let Some(scope) = scope_of(path, library_root) {
                    moved_scopes.insert(scope);
                }
            }
            Err(err) => {
                // Only the file's name may reach a log line — the sweep must
                // not leak which project or session it belongs to.
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                eprintln!("warning: could not move '{name:?}' to trash: {err}");
            }
        }
    }
    if moved > 0 {
        // Prune only the folders that actually emptied, never all of them.
        prune_session_layout_dirs(library_root, &moved_scopes);
    }
    moved
}

/// Moves an unreferenced file into the sweep's `.trash` batch folder.
///
/// The file keeps its session-relative path
/// (`<p_id>/<s_id>/images/<name>`), and the destination name is suffixed
/// rather than replaced, so two same-named orphans (drone folders repeat
/// `DJI_0001.JPG` in every session) can never overwrite each other.
fn trash_orphan(path: &Path, library_root: &Path, batch: &Path) -> std::io::Result<()> {
    let rel = path
        .strip_prefix(library_root.join("projects"))
        .map_err(|_| std::io::ErrorKind::InvalidInput)?;
    let dir = batch.join(rel.parent().unwrap_or_else(|| Path::new("")));
    fs::create_dir_all(&dir)?;
    let name = path
        .file_name()
        .ok_or(std::io::ErrorKind::InvalidInput)?
        .to_string_lossy();
    for n in 1..=TRASH_MAX_SUFFIX {
        let dest = dir.join(suffixed_name(&name, n));
        match move_no_clobber(path, &dest) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            other => return other,
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Upper bound on suffix attempts before an orphan is left in place.
const TRASH_MAX_SUFFIX: u32 = 1000;

/// Creates the per-sweep trash batch folder: `<library_root>/.trash/<unix_secs>-<pid>`.
///
/// All files a single sweep removes share one batch, so a timestamped
/// `.trash` folder can be restored wholesale, and two sweeps (or two app
/// instances) can never write into each other's batch.
pub(crate) fn new_trash_batch(library_root: &Path) -> PathBuf {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    library_root
        .join(".trash")
        .join(format!("{secs}-{}", std::process::id()))
}

/// How long a `.trash` batch folder survives before a sweep is allowed to
/// purge it. Batch folders are the user's undo window, so deletion is hard
/// deletes and only ever inside `.trash`.
const TRASH_RETENTION: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 60 * 60);

/// Removes `.trash` batch folders whose timestamps are older than
/// [`TRASH_RETENTION`].
///
/// Only folders named `<secs>-<...>` are treated as batch folders; anything
/// else a user (or another tool) left in `.trash` is ignored.
fn purge_old_trash_batches(library_root: &Path, now: std::time::SystemTime) {
    let now_secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_secs())
        .unwrap_or_default();
    let Ok(batches) = fs::read_dir(library_root.join(".trash")) else {
        return;
    };
    for batch in batches.flatten() {
        let path = batch.path();
        if !path.is_dir() {
            // Not a batch folder (e.g. a stray file) — none of our business.
            continue;
        }
        let batch_name = batch.file_name().to_string_lossy().into_owned();
        let Some(secs) = batch_name
            .split('-')
            .next()
            .and_then(|prefix| prefix.parse::<u64>().ok())
        else {
            continue;
        };
        if now_secs.saturating_sub(secs) > TRASH_RETENTION.as_secs() {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Moves a file without overwriting a destination. Across filesystems,
/// stage and sync a private copy beside the destination before publication.
fn move_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    move_no_clobber_with(from, to, |from, to| fs::hard_link(from, to))
}

fn move_no_clobber_with(
    from: &Path,
    to: &Path,
    try_link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match try_link(from, to) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => return Err(err),
        Err(_) => {
            let parent = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let mut staged = NamedTempFile::new_in(parent)?;
            io::copy(&mut fs::File::open(from)?, &mut staged)?;
            staged.as_file().sync_all()?;
            staged
                .into_temp_path()
                .persist_noclobber(to)
                .map_err(|err| err.error)?;
        }
    }
    remove_source_and_unlink_target_on_failure(from, to)
}

/// Removes `from`, and if that fails undoes the published `to` so no
/// half-moved state is left behind.
fn remove_source_and_unlink_target_on_failure(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::remove_file(from) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(to);
            Err(err)
        }
    }
}

/// The `(project_id, session_id)` a library path belongs to.
fn scope_of(path: &Path, library_root: &Path) -> Option<(String, String)> {
    let rel = path.strip_prefix(library_root.join("projects")).ok()?;
    let mut components = rel.iter();
    let project = components.next()?.to_string_lossy().into_owned();
    let session = components.next()?.to_string_lossy().into_owned();
    Some((project, session))
}

/// Best effort rescue of a removed session's leftover folder into `.trash`.
///
/// The image rows are already deleted by the time this runs, so the
/// background sweep — which only walks sessions the database still knows —
/// will never revisit this folder. Whatever
/// [`remove_session_files`](`self::remove_session_files`) could not delete is
/// therefore moved into a fresh `.trash` batch, keeping
/// `projects/<p>/sessions/<s>/images/<name>`: the whole `images` folder is
/// renamed first, and only if that is refused (cross-device, name clash) are
/// its files moved one by one with the same no-clobber helpers the sweep
/// uses. When everything moved, the emptied folder chain is pruned.
///
/// Returns `true` when nothing is left behind (folder already gone, or every
/// file rescued); `false` means files remain on disk in the session folder.
pub(crate) fn trash_session_folder(
    library_root: &Path,
    project_id: &str,
    session_id: &str,
) -> bool {
    let batch = new_trash_batch(library_root);
    rescue_session_into(library_root, project_id, session_id, &batch)
}

fn rescue_session_into(
    library_root: &Path,
    project_id: &str,
    session_id: &str,
    batch: &Path,
) -> bool {
    let images = session_images_dir(library_root, project_id, session_id);
    match fs::symlink_metadata(&images) {
        Err(err) => return err.kind() == io::ErrorKind::NotFound,
        Ok(metadata) if !metadata.is_dir() => return false,
        Ok(_) => {}
    }
    let dest = batch
        .join(project_id)
        .join("sessions")
        .join(session_id)
        .join("images");
    let renamed = dest.parent().is_some_and(|parent| {
        fs::create_dir_all(parent).is_ok() && fs::rename(&images, &dest).is_ok()
    });
    if !renamed && !rescue_directory(&images, library_root, batch) {
        return false;
    }
    for parent in images.ancestors().skip(1).take(3) {
        if fs::remove_dir(parent).is_err() {
            break;
        }
    }
    true
}

/// Rescue regular files and empty subdirectories. A successful final rmdir
/// proves that no unreadable or concurrently added entry was left behind.
fn rescue_directory(dir: &Path, library_root: &Path, batch: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                rescue_directory(&path, library_root, batch);
            }
            Ok(kind) if kind.is_file() => {
                if let Err(err) = trash_orphan(&path, library_root, batch) {
                    eprintln!(
                        "warning: could not rescue a session file ({:?})",
                        err.kind()
                    );
                }
            }
            _ => {}
        }
    }
    fs::remove_dir(dir).is_ok()
}

/// Files sitting in a known session's `images` folder, and nowhere else.
///
/// The layout is `projects/<p_id>/sessions/<s_id>/images/<file>`.
/// Only folders whose `(p_id, s_id)` exists in `known_scopes` are traversed.
fn library_image_files(
    library_root: &Path,
    known_scopes: &std::collections::HashSet<(String, String)>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(projects) = fs::read_dir(library_root.join("projects")) else {
        return files;
    };
    for project in projects.flatten() {
        if !is_layout_id(&project.file_name()) {
            continue;
        }
        let project_id = project.file_name().to_string_lossy().into_owned();
        let Ok(sessions) = fs::read_dir(project.path().join("sessions")) else {
            continue;
        };
        for session in sessions.flatten() {
            if !is_layout_id(&session.file_name()) {
                continue;
            }
            let session_id = session.file_name().to_string_lossy().into_owned();
            if !known_scopes.contains(&(project_id.clone(), session_id)) {
                // Not in this database — leave untouched.
                continue;
            }
            let Ok(images) = fs::read_dir(session.path().join("images")) else {
                continue;
            };
            for image in images.flatten() {
                let path = image.path();
                if path.is_file() {
                    files.push(path);
                }
            }
        }
    }
    files
}

/// A single path segment that cannot climb out of the library layout.
fn is_layout_id(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

/// The comparison form of a path: canonical when possible, else absolute.
fn normalize_path(path: &Path) -> String {
    dunce::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

/// Removes empty layout directories for known scopes under `projects/`.
///
/// Unlike a generic recursive walk, this only prunes directory levels that
/// belong to the known session layout and will never remove arbitrary folders
/// or files outside that structure (such as `.trash/`).
fn prune_session_layout_dirs(
    library_root: &Path,
    known_scopes: &std::collections::HashSet<(String, String)>,
) {
    let projects_root = library_root.join("projects");
    for (project_id, session_id) in known_scopes {
        let session_dir = projects_root
            .join(project_id)
            .join("sessions")
            .join(session_id);
        let _ = fs::remove_dir(session_dir.join("images"));
        let _ = fs::remove_dir(&session_dir);
        let _ = fs::remove_dir(projects_root.join(project_id).join("sessions"));
        let _ = fs::remove_dir(projects_root.join(project_id));
    }
}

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
fn scan_sources(
    sources: &[String],
    from_folder: bool,
    warnings: &mut Vec<ImportWarning>,
) -> Vec<Result<ImportCandidate, RejectedFile>> {
    let mut entries: Vec<Result<ImportCandidate, RejectedFile>> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    if from_folder {
        for source in sources {
            let mut here: Vec<PathBuf> = Vec::new();
            collect_image_files(Path::new(source), 1, &mut here, warnings);
            here.sort();
            files.extend(here);
        }
    } else {
        for source in sources {
            let path = PathBuf::from(source);
            match fs::metadata(&path) {
                Ok(metadata) if !metadata.is_file() => entries.push(Err(RejectedFile {
                    source_path: source.clone(),
                    reason: ImportError::NotAFile {
                        path: source.clone(),
                    },
                })),
                Ok(_) if !is_import_extension(&path) => entries.push(Err(RejectedFile {
                    source_path: source.clone(),
                    reason: ImportError::UnsupportedFormat {
                        path: source.clone(),
                        extension: extension_of(&file_name_of(&path)),
                    },
                })),
                Ok(_) => files.push(path),
                Err(err) => entries.push(Err(RejectedFile {
                    source_path: source.clone(),
                    reason: ImportError::CopyFailed {
                        path: source.clone(),
                        reason: err.to_string(),
                    },
                })),
            }
        }
    }

    entries.extend(hash_all(files));
    entries
}

/// How many files are hashed at once during a scan.
///
/// Hashing is pure (no database, no writes), so it parallelizes safely; the
/// bound keeps a slow SD-card reader from thrashing on too many interleaved
/// reads, and four open files is far below the 256-descriptor concern.
const SCAN_WORKERS: usize = 4;

/// Hashes every file, up to [`SCAN_WORKERS`] at a time, in input order.
///
/// Order is part of the contract: the planner and every test expect results
/// in the same order as `files`.
fn hash_all(files: Vec<PathBuf>) -> Vec<Result<ImportCandidate, RejectedFile>> {
    if files.len() < 2 {
        return files.into_iter().map(|path| hash_file(&path)).collect();
    }
    let chunk_size = files.len().div_ceil(SCAN_WORKERS);
    let mut results = Vec::new();
    std::thread::scope(|scope| {
        let chunks: Vec<_> = files.chunks(chunk_size).collect();
        results.resize_with(chunks.len(), Vec::new);
        for (chunk, output) in chunks.into_iter().zip(&mut results) {
            scope.spawn(move || output.extend(chunk.iter().map(|path| hash_file(path))));
        }
    });
    results.into_iter().flatten().collect()
}

/// The deepest subfolder level a folder import walks.
///
/// Camera cards nest a couple of levels at most (`DCIM/100MEDIA`); the cap
/// keeps picking a huge parent from walking the whole disk, and bounds any
/// symlink cycle.
const MAX_FOLDER_DEPTH: usize = 6;

/// Collects importable image files under `dir`, recursively walking subfolders up to 6 levels.
///
/// Hidden entries (names starting with `.`, which covers `.trash`) and symlinked
/// directories are not traversed (preventing loops and runaway traversal). Symlinked
/// image files pointing to regular files are accepted. Unreadable subfolders are skipped
/// without aborting.
fn collect_image_files(
    dir: &Path,
    depth: usize,
    files: &mut Vec<PathBuf>,
    warnings: &mut Vec<ImportWarning>,
) {
    let warning = |path: &Path, reason: String| ImportWarning {
        source_path: path.display().to_string(),
        reason,
    };
    if depth > MAX_FOLDER_DEPTH {
        warnings.push(warning(
            dir,
            format!("folder exceeds scan depth {MAX_FOLDER_DEPTH}"),
        ));
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            warnings.push(warning(dir, format!("cannot scan folder: {}", err.kind())));
            return;
        }
    };
    for result in entries {
        let entry = match result {
            Ok(entry) => entry,
            Err(err) => {
                warnings.push(warning(
                    dir,
                    format!("cannot read folder entry: {}", err.kind()),
                ));
                continue;
            }
        };
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect_image_files(&path, depth + 1, files, warnings),
            Ok(kind) if kind.is_file() && is_import_extension(&path) => files.push(path),
            Ok(kind) if kind.is_symlink() && is_import_extension(&path) => {
                match fs::metadata(&path) {
                    Ok(meta) if meta.is_file() => files.push(path),
                    Err(err) => warnings.push(warning(
                        &path,
                        format!("cannot inspect linked file: {}", err.kind()),
                    )),
                    _ => {}
                }
            }
            Err(err) => warnings.push(warning(
                &path,
                format!("cannot inspect entry: {}", err.kind()),
            )),
            _ => {}
        }
    }
}

/// A path's file name, or an empty string when it has none.
fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A path reduced to its file name, for logs that must not carry a session id.
fn file_label(path: &Path) -> String {
    file_name_of(path)
}

/// Whether the path's extension is one this module imports.
fn is_import_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "dng")
    )
}

/// Reads one source once, for its header and SHA-256. Does not copy it.
fn hash_file(path: &Path) -> Result<ImportCandidate, RejectedFile> {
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
    hasher.update(&probe.header);
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buffer).map_err(io_fail)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(ImportCandidate {
        content_hash: ContentHash(hex(&hasher.finalize())),
        ..probe
    })
}

/// Lowercase hex encoding of a digest.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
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
mod tests {
    use super::*;
    use crate::models::session::SessionStatus;
    use crate::modules::module_01::flight_session::{
        create_session, get_images_by_session, init_schema, insert_image,
    };
    use crate::modules::module_01::metadata_extractor::extract_metadata;

    /// Minimal little-endian TIFF with ImageWidth/ImageLength, enough for
    /// `read_dng` to report dimensions without decoding pixels.
    fn tiff_with_dimensions(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00]);
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        for (tag, value) in [(256u16, width), (257u16, height)] {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes()); // LONG
            bytes.extend_from_slice(&1u32.to_le_bytes()); // count
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        bytes
    }

    fn write_jpeg(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([(x * 30) as u8, (y * 30) as u8, 64])
        });
        let file = std::fs::File::create(&path).expect("create jpeg");
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.encode_image(&image).expect("encode synthetic jpeg");
        path
    }

    /// A synthetic JPEG whose long edge is `size` pixels, for tests that
    /// need to clear (or deliberately stay under) the blur-scoring cap.
    fn write_jpeg_sized(dir: &Path, name: &str, size: u32) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(size, size, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 64])
        });
        let file = std::fs::File::create(&path).expect("create jpeg");
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.encode_image(&image).expect("encode synthetic jpeg");
        path
    }

    fn write_jpeg_seeded(dir: &Path, name: &str, seed: u8) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([seed.wrapping_add((x * 3) as u8), (y * 5) as u8, 64])
        });
        let file = std::fs::File::create(&path).expect("create jpeg");
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.encode_image(&image).expect("encode synthetic jpeg");
        path
    }

    fn image_row(session_id: Uuid, file_path: &str, hash: &str) -> Image {
        Image {
            id: Uuid::new_v4(),
            session_id,
            file_path: file_path.to_string(),
            location_lat: None,
            location_lon: None,
            captured_at: None,
            gps_altitude_m: None,
            width: None,
            height: None,
            format: Some("jpeg".to_string()),
            make: None,
            camera_model: None,
            source_path: None,
            content_hash: Some(hash.to_string()),
            file_size: None,
            raw_sibling_id: None,
            analysis_ready: Some(true),
            blur_score: None,
            is_blurry: None,
            heading_deg: None,
        }
    }

    fn write_dng(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, tiff_with_dimensions(width, height)).expect("write synthetic dng");
        path
    }

    /// A high-frequency checkerboard JPEG, `size` pixels square — scores as
    /// sharp. `phase` shifts the tile pattern, so otherwise-identical
    /// checkerboards get distinct file bytes (and therefore distinct
    /// content hashes) instead of colliding as duplicates on re-import.
    fn write_checkerboard_jpeg_phased(dir: &Path, name: &str, size: u32, phase: u32) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(size, size, |x, y| {
            let v = if ((x + phase) / 4 + y / 4).is_multiple_of(2) {
                0u8
            } else {
                255u8
            };
            image::Rgb([v, v, v])
        });
        let file = std::fs::File::create(&path).expect("create jpeg");
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.encode_image(&image).expect("encode synthetic jpeg");
        path
    }

    /// [`write_checkerboard_jpeg_phased`] with no phase shift.
    fn write_checkerboard_jpeg(dir: &Path, name: &str, size: u32) -> PathBuf {
        write_checkerboard_jpeg_phased(dir, name, size, 0)
    }

    /// A flat, single-colour JPEG, `size` pixels square — zero Laplacian
    /// response everywhere, so it scores as blurry relative to any textured
    /// sibling.
    fn write_flat_jpeg(dir: &Path, name: &str, size: u32) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_pixel(size, size, image::Rgb([128, 128, 128]));
        let file = std::fs::File::create(&path).expect("create jpeg");
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.encode_image(&image).expect("encode synthetic jpeg");
        path
    }

    /// Encodes `image` as JPEG bytes in memory (no file), for embedding as a
    /// DNG's preview.
    fn encode_jpeg_bytes(image: &image::RgbImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
        encoder.encode_image(image).expect("encode preview jpeg");
        bytes
    }

    /// A minimal single-IFD TIFF/DNG whose `PreviewImageStart`/
    /// `PreviewImageLength` tags (50981/50982) point at a real, decodable
    /// embedded JPEG — unlike [`tiff_with_dimensions`]/[`write_dng`] above,
    /// which carry no preview at all, this is enough for
    /// `dng_preview::read_dng_preview` to locate the bytes *and* for
    /// `image::load_from_memory` to decode them.
    fn write_dng_with_jpeg_preview(dir: &Path, name: &str, jpeg: &[u8]) -> PathBuf {
        const PREVIEW_IMAGE_START: u16 = 50981;
        const PREVIEW_IMAGE_LENGTH: u16 = 50982;
        let path = dir.join(name);

        let header_len = 8u32;
        let entry_count = 2u16;
        let ifd_len = 2 + u32::from(entry_count) * 12 + 4;
        let jpeg_offset = header_len + ifd_len;

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00]); // "II", TIFF magic 42
        bytes.extend_from_slice(&header_len.to_le_bytes()); // IFD0 offset
        bytes.extend_from_slice(&entry_count.to_le_bytes());
        // PreviewImageStart: LONG, count 1, value = jpeg_offset
        bytes.extend_from_slice(&PREVIEW_IMAGE_START.to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&jpeg_offset.to_le_bytes());
        // PreviewImageLength: LONG, count 1, value = jpeg.len()
        bytes.extend_from_slice(&PREVIEW_IMAGE_LENGTH.to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes()); // next IFD offset: none
        bytes.extend_from_slice(jpeg);

        fs::write(&path, &bytes).expect("write dng with preview");
        path
    }

    fn test_db() -> Mutex<Connection> {
        let conn = Connection::open_in_memory().expect("in-memory db");
        init_schema(&conn).expect("schema");
        Mutex::new(conn)
    }

    fn session(db: &Mutex<Connection>) -> Uuid {
        let conn = db.lock().expect("db lock");
        create_session(
            &conn,
            crate::modules::module_01::create_project(&conn, "Test Project".to_string(), None)
                .expect("project")
                .id,
            Some("Session".to_string()),
        )
        .expect("session")
        .id
    }

    /// Runs the deferred blur scoring to completion, as the background task
    /// does after an import.
    fn score_all(db: &Mutex<Connection>, session_id: Uuid) -> super::super::blur_task::BlurSummary {
        super::super::blur_task::score_pending(
            db,
            session_id,
            &std::sync::atomic::AtomicBool::new(false),
            |_| {},
        )
        .expect("blur scoring")
    }

    fn queued_count(db: &Mutex<Connection>) -> i64 {
        db.lock()
            .expect("db lock")
            .query_row("SELECT COUNT(*) FROM blur_queue", [], |row| row.get(0))
            .expect("count queue")
    }

    fn sources(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|path| path.display().to_string())
            .collect()
    }

    #[test]
    fn copies_into_library_and_survives_source_removal() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0001.JPG");

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");

        assert_eq!(report.imported_image_ids.len(), 1);
        assert!(report.rejected.is_empty(), "{:?}", report.rejected);
        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert_eq!(images.len(), 1);
        let stored = &images[0];
        assert_eq!(stored.id.to_string(), report.imported_image_ids[0]);
        assert!(stored.file_path.starts_with(
            fs::canonicalize(library.path())
                .expect("canonical library")
                .to_string_lossy()
                .as_ref()
        ));
        assert!(stored.file_path.ends_with("DJI_0001.JPG"));
        assert_eq!(
            stored.source_path.as_deref(),
            Some(source.to_str().unwrap())
        );
        assert!(stored.content_hash.is_some());
        assert!(stored.analysis_ready == Some(true));
        assert!(std::path::Path::new(&stored.file_path).is_file());

        // The whole point: the original can disappear.
        fs::remove_dir_all(source_dir.path()).expect("remove source");
        assert!(extract_metadata(std::path::Path::new(&stored.file_path)).is_ok());
    }

    #[test]
    fn import_persists_a_blur_score() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        // At the scoring cap's long edge, so it clears meets_scoring_size
        // and is actually scored (not left unscored for being too small).
        let source = write_jpeg_sized(
            source_dir.path(),
            "DJI_0001.JPG",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        );

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 1);

        score_all(&db, session_id);

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert_eq!(images.len(), 1);
        assert!(
            images[0].blur_score.is_some(),
            "a decodable JPEG at or above the scoring cap should get a blur score"
        );
    }

    #[test]
    fn small_source_image_is_not_scored_to_avoid_upscaling() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        // write_jpeg's 8x8 source is far below the scoring cap.
        let source = write_jpeg(source_dir.path(), "DJI_0002.JPG");

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 1);

        score_all(&db, session_id);

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert_eq!(images.len(), 1);
        assert!(
            images[0].blur_score.is_none(),
            "upscaling a tiny source would score it falsely blurry"
        );
    }

    #[test]
    fn session_import_flags_one_clear_outlier_among_sharp_images() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        let mut source_paths: Vec<PathBuf> = (0..5)
            .map(|n| {
                write_checkerboard_jpeg_phased(
                    source_dir.path(),
                    &format!("sharp{n}.jpg"),
                    blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                    n,
                )
            })
            .collect();
        source_paths.push(write_flat_jpeg(
            source_dir.path(),
            "blurry.jpg",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        ));

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&source_paths),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 6);

        score_all(&db, session_id);

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert_eq!(images.len(), 6);

        let blurry = images
            .iter()
            .find(|img| img.file_path.ends_with("blurry.jpg"))
            .expect("blurry row");
        assert_eq!(
            blurry.is_blurry,
            Some(true),
            "a flat image among sharp checkerboards is a clear relative outlier: {blurry:?}"
        );
        for sharp in images
            .iter()
            .filter(|img| !img.file_path.ends_with("blurry.jpg"))
        {
            assert_eq!(
                sharp.is_blurry,
                Some(false),
                "a sharp checkerboard among its own kind should not be flagged: {sharp:?}"
            );
        }
    }

    #[test]
    fn pair_import_scores_both_the_jpeg_and_the_dng_preview() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        write_checkerboard_jpeg(
            source_dir.path(),
            "DJI_0001.JPG",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        );
        let preview = encode_jpeg_bytes(&image::RgbImage::from_fn(
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            |x, y| {
                let v = if (x / 4 + y / 4).is_multiple_of(2) {
                    0u8
                } else {
                    255u8
                };
                image::Rgb([v, v, v])
            },
        ));
        write_dng_with_jpeg_preview(source_dir.path(), "DJI_0001.DNG", &preview);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("pair import");
        assert_eq!(report.imported_image_ids.len(), 2, "{report:?}");

        score_all(&db, session_id);

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        let jpeg_row = images
            .iter()
            .find(|img| img.file_path.ends_with(".JPG"))
            .expect("jpeg row");
        let dng_row = images
            .iter()
            .find(|img| img.file_path.ends_with(".DNG"))
            .expect("dng row");
        assert!(
            jpeg_row.blur_score.is_some(),
            "the jpeg half should be scored: {jpeg_row:?}"
        );
        assert_eq!(
            dng_row.blur_score, jpeg_row.blur_score,
            "a paired dng is never scored independently; its score is copied from its jpeg: {dng_row:?}"
        );
        assert_eq!(
            dng_row.is_blurry, jpeg_row.is_blurry,
            "a paired dng mirrors its jpeg's flag rather than being classified on its own score"
        );
    }

    #[test]
    fn pair_import_does_not_queue_the_paired_dng_for_independent_scoring() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        write_checkerboard_jpeg(
            source_dir.path(),
            "DJI_0001.JPG",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        );
        let preview = encode_jpeg_bytes(&image::RgbImage::from_fn(
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            |x, y| {
                let v = if (x / 4 + y / 4).is_multiple_of(2) {
                    0u8
                } else {
                    255u8
                };
                image::Rgb([v, v, v])
            },
        ));
        write_dng_with_jpeg_preview(source_dir.path(), "DJI_0001.DNG", &preview);

        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("pair import");

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        let jpeg_id = images
            .iter()
            .find(|img| img.file_path.ends_with(".JPG"))
            .expect("jpeg row")
            .id;
        let dng_id = images
            .iter()
            .find(|img| img.file_path.ends_with(".DNG"))
            .expect("dng row")
            .id;
        assert!(
            super::super::blur_queue::is_queued(&conn, jpeg_id).expect("jpeg queued check"),
            "the jpeg half is the only one that needs decoding"
        );
        assert!(
            !super::super::blur_queue::is_queued(&conn, dng_id).expect("dng queued check"),
            "a paired dng must not be queued for an independent, redundant decode"
        );
    }

    #[test]
    fn standalone_dng_import_does_not_queue_it_for_scoring() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_dng(source_dir.path(), "DJI_0004.DNG", 4000, 3000);

        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert_eq!(images.len(), 1);
        assert!(
            !super::super::blur_queue::is_queued(&conn, images[0].id).expect("dng queued check"),
            "a standalone dng's score is never used by reclassify_session_blur, \
             so decoding it would just be thrown away"
        );
    }

    #[test]
    fn import_defers_blur_scoring_and_queues_every_image() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let paths: Vec<PathBuf> = (0..3)
            .map(|n| {
                write_checkerboard_jpeg_phased(
                    source_dir.path(),
                    &format!("img{n}.jpg"),
                    blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                    n,
                )
            })
            .collect();

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&paths),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 3);

        {
            let conn = db.lock().expect("db lock");
            let images = get_images_by_session(&conn, session_id).expect("images");
            assert!(
                images.iter().all(|img| img.blur_score.is_none()),
                "import must not score inline"
            );
        }
        assert_eq!(queued_count(&db), 3, "every imported row is queued");

        let summary = score_all(&db, session_id);
        assert_eq!((summary.done, summary.total), (3, 3));
        assert!(!summary.cancelled);
        assert_eq!(queued_count(&db), 0, "the queue is drained");
        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert!(images.iter().all(|img| img.blur_score.is_some()));
    }

    #[test]
    fn a_cancelled_run_scores_nothing_and_keeps_the_queue() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg_sized(
            source_dir.path(),
            "DJI_0001.JPG",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        );
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let summary = super::super::blur_task::score_pending(
            &db,
            session_id,
            &std::sync::atomic::AtomicBool::new(true),
            |_| {},
        )
        .expect("cancelled run");
        assert!(summary.cancelled);
        assert_eq!(summary.done, 0);
        assert_eq!(queued_count(&db), 1, "unfinished work stays queued");

        // The next run (for example after a restart) finishes it.
        let resumed = score_all(&db, session_id);
        assert_eq!((resumed.done, resumed.cancelled), (1, false));
        assert_eq!(queued_count(&db), 0);
    }

    #[test]
    fn an_unscorable_image_is_dequeued_and_counted() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        // 8x8: below the scoring cap, so it can never be scored.
        let source = write_jpeg(source_dir.path(), "tiny.jpg");
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let summary = score_all(&db, session_id);
        assert_eq!((summary.done, summary.unscorable), (1, 1));
        assert_eq!(queued_count(&db), 0, "unscorable is final, not retried");
        let again = score_all(&db, session_id);
        assert_eq!(again.total, 0, "nothing is left to retry");
    }

    #[test]
    fn a_panicking_scorer_counts_as_unscorable_and_does_not_end_the_run() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let paths = [
            write_checkerboard_jpeg_phased(
                source_dir.path(),
                "good.jpg",
                blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                0,
            ),
            write_checkerboard_jpeg_phased(
                source_dir.path(),
                "bad.jpg",
                blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                1,
            ),
        ];
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&paths),
            false,
            |_, _, _| {},
        )
        .expect("import");

        // A decoder bug on one malformed file must not unwind out of the run
        // (that would leave the caller's task "running" forever).
        let summary = super::super::blur_task::score_pending_with(
            &db,
            session_id,
            &std::sync::atomic::AtomicBool::new(false),
            &|path| {
                if path.file_name().is_some_and(|name| name == "bad.jpg") {
                    panic!("simulated decoder bug");
                }
                Some(1.0)
            },
            |_| {},
        )
        .expect("the run survives a panicking scorer");
        assert_eq!((summary.done, summary.unscorable), (2, 1));
        assert_eq!(
            queued_count(&db),
            0,
            "the panicked image is dequeued, not retried"
        );
    }

    #[test]
    fn a_queue_row_that_can_never_be_scored_is_dequeued_not_left_pending() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0004.JPG");
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");
        {
            let conn = db.lock().expect("db lock");
            conn.execute("UPDATE image SET format = 'bmp'", [])
                .expect("corrupt the format");
            let work = super::super::blur_queue::pending_for_session(&conn, session_id)
                .expect("work list");
            assert!(work.is_empty(), "an unknown format cannot be scored");
        }
        assert_eq!(
            queued_count(&db),
            0,
            "it must not linger and keep the session pending on every launch"
        );
    }

    #[test]
    fn queue_rows_of_deleted_images_do_not_keep_a_session_pending() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0003.JPG");
        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("import");
        let image_id = Uuid::parse_str(&report.imported_image_ids[0]).expect("image id");

        let conn = db.lock().expect("db lock");
        assert_eq!(
            super::super::blur_queue::pending_sessions(&conn).expect("pending"),
            vec![session_id]
        );
        crate::modules::module_01::flight_session::delete_image_row(&conn, image_id)
            .expect("delete row");
        assert!(
            super::super::blur_queue::pending_sessions(&conn)
                .expect("pending")
                .is_empty(),
            "the orphan queue row is pruned"
        );
    }

    #[test]
    fn reimport_is_a_duplicate_and_writes_nothing() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0002.JPG");

        let first = run_import(
            &db,
            library.path(),
            session_id,
            &sources(std::slice::from_ref(&source)),
            false,
            |_, _, _| {},
        )
        .expect("first import");
        assert_eq!(first.imported_image_ids.len(), 1);

        let second = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("second import");
        assert!(second.imported_image_ids.is_empty());
        assert_eq!(second.duplicates.len(), 1);
        let conn = db.lock().expect("db lock");
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    }

    #[test]
    fn existing_destination_is_imported_under_a_suffix() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0003.JPG");

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");
        let existing = dest_dir.join("DJI_0003.JPG");
        fs::write(&existing, b"not the same bytes").expect("preexisting");

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        assert_eq!(report.imported_image_ids.len(), 1);
        // The file already there is untouched; the import takes a new name.
        assert_eq!(
            fs::read(&existing).expect("existing"),
            b"not the same bytes"
        );
        assert!(dest_dir.join("DJI_0003 (2).JPG").is_file());
        let conn = db.lock().expect("db lock");
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    }

    #[test]
    fn dng_without_jpeg_is_imported_but_not_analysis_ready() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_dng(source_dir.path(), "DJI_0004.DNG", 4000, 3000);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 1);
        assert_eq!(report.not_analysis_ready, report.imported_image_ids);

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).unwrap();
        assert_eq!(images[0].analysis_ready, Some(false));
        assert_eq!(images[0].raw_sibling_id, None);
        assert_eq!(images[0].width, Some(4000));
        assert_eq!(
            images[0].format.as_deref(),
            Some("dng"),
            "format comes from the classifier, not the parser"
        );
        let error = analysis_input(&conn, images[0].id).expect_err("not ready");
        assert!(matches!(
            error,
            ImportFailure::Import(ImportError::NotAnalysisReady { .. })
        ));
    }

    #[test]
    fn jpeg_dng_pair_is_linked_and_analysis_uses_the_jpeg() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0005.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0005.DNG", 4000, 3000);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg, dng]),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 2);
        assert!(report.not_analysis_ready.is_empty());

        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).unwrap();
        assert_eq!(images.len(), 2);
        let jpeg_row = images
            .iter()
            .find(|image| image.format.as_deref() == Some("jpeg"))
            .expect("jpeg row");
        let dng_row = images
            .iter()
            .find(|image| image.format.as_deref() == Some("dng"))
            .expect("dng row");
        assert_eq!(jpeg_row.raw_sibling_id, Some(dng_row.id));
        assert_eq!(dng_row.raw_sibling_id, Some(jpeg_row.id));
        assert_eq!(jpeg_row.analysis_ready, Some(true));
        assert_eq!(dng_row.analysis_ready, Some(true));

        let projection = analysis_input(&conn, dng_row.id).expect("dng input");
        assert_eq!(projection.path, jpeg_row.file_path);
        let jpeg_projection = analysis_input(&conn, jpeg_row.id).expect("jpeg input");
        assert_eq!(jpeg_projection.path, jpeg_row.file_path);
    }

    #[test]
    fn failed_insert_deletes_the_copy() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0007.JPG");
        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        let dest = dest_dir.join("DJI_0007.JPG");
        // The row stores the canonical path the copy will use. On macOS the
        // temp directory is a symlink, so comparing the raw path misses.
        fs::create_dir_all(&dest_dir).expect("dest dir");
        fs::write(&dest, b"placeholder").expect("placeholder");
        let canonical = dunce::canonicalize(&dest).expect("canonical dest");
        fs::remove_file(&dest).expect("remove placeholder");
        // A row already owns the destination path although no file exists:
        // the insert hits the UNIQUE constraint after the copy succeeded.
        let conflict = Image {
            id: Uuid::new_v4(),
            session_id,
            file_path: canonical.display().to_string(),
            location_lat: None,
            location_lon: None,
            captured_at: None,
            gps_altitude_m: None,
            width: None,
            height: None,
            format: Some("jpeg".to_string()),
            make: None,
            camera_model: None,
            source_path: None,
            content_hash: None,
            file_size: None,
            raw_sibling_id: None,
            analysis_ready: Some(true),
            blur_score: None,
            is_blurry: None,
            heading_deg: None,
        };
        {
            let conn = db.lock().expect("db lock");
            insert_image(&conn, &conflict).expect("conflicting row");
        }

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert!(report.imported_image_ids.is_empty());
        assert_eq!(report.rejected.len(), 1);
        assert!(matches!(
            report.rejected[0].reason,
            ImportError::RecordFailed { .. }
        ));
        assert!(!canonical.exists());
        let conn = db.lock().expect("db lock");
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    }

    #[test]
    fn two_same_named_files_in_one_batch_both_import() {
        let first_dir = tempfile::tempdir().expect("first dir");
        let second_dir = tempfile::tempdir().expect("second dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let first = write_jpeg_seeded(first_dir.path(), "DJI_0020.JPG", 1);
        let second = write_jpeg_seeded(second_dir.path(), "DJI_0020.JPG", 200);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[first, second]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        assert_eq!(report.imported_image_ids.len(), 2);
        assert!(report.rejected.is_empty());
        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        assert!(dest_dir.join("DJI_0020.JPG").is_file());
        assert!(dest_dir.join("DJI_0020 (2).JPG").is_file());
    }

    #[test]
    fn record_images_rejects_a_duplicate_that_appeared_after_planning() {
        let db = test_db();
        let session_id = session(&db);
        {
            let conn = db.lock().expect("db lock");
            insert_image(&conn, &image_row(session_id, "/lib/first.jpg", "H")).expect("row");
        }

        let later = image_row(session_id, "/lib/second.jpg", "H");
        match record_images(&db, session_id, std::slice::from_ref(&later)) {
            Ok(Recorded::Duplicate(existing)) => {
                assert_eq!(existing.index, 0);
            }
            Ok(Recorded::Inserted) => panic!("the duplicate slipped through"),
            Err(err) => panic!("record failed: {err}"),
        }
        let conn = db.lock().expect("db lock");
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    }

    #[test]
    fn pair_with_an_unpersistable_jpeg_still_imports_the_dng() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0021.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0021.DNG", 4000, 3000);

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");

        // Hash both, then delete the JPEG source so its copy fails.
        let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
        let dng_candidate = hash_file(&dng).expect("hash dng");
        fs::remove_file(&jpeg).expect("remove jpeg source");
        let outcomes = ImportScope {
            db: &db,
            dest_dir: &dest_dir,
            session_id,
        }
        .pair(&jpeg_candidate, &dng_candidate);
        assert!(matches!(&outcomes[0], CandidateOutcome::Rejected { .. }));
        assert!(matches!(
            &outcomes[1],
            CandidateOutcome::Imported(file) if file.not_analysis_ready
        ));
        let conn = db.lock().expect("db lock");
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    }

    #[test]
    fn pair_with_an_unpersistable_dng_still_imports_the_jpeg() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0022.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0022.DNG", 4000, 3000);

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");

        let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
        let dng_candidate = hash_file(&dng).expect("hash dng");
        fs::remove_file(&dng).expect("remove dng source");
        let outcomes = ImportScope {
            db: &db,
            dest_dir: &dest_dir,
            session_id,
        }
        .pair(&jpeg_candidate, &dng_candidate);
        assert!(matches!(
            &outcomes[0],
            CandidateOutcome::Imported(file) if !file.not_analysis_ready
        ));
        assert!(matches!(&outcomes[1], CandidateOutcome::Rejected { .. }));
        let conn = db.lock().expect("db lock");
        let rows = get_images_by_session(&conn, session_id).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].format.as_deref(), Some("jpeg"));
    }

    #[test]
    fn pair_keeps_one_shared_suffix_when_the_jpeg_name_is_taken() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0023.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0023.DNG", 4000, 3000);

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");
        fs::write(dest_dir.join("DJI_0023.JPG"), b"already here").expect("existing");

        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg, dng]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        assert!(dest_dir.join("DJI_0023 (2).JPG").is_file());
        assert!(dest_dir.join("DJI_0023 (2).DNG").is_file());
        assert_eq!(
            fs::read(dest_dir.join("DJI_0023.JPG")).expect("existing"),
            b"already here"
        );
    }

    #[test]
    fn persist_single_tries_the_next_suffix_when_one_is_claimed() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let dest_dir = tempfile::tempdir().expect("dest dir");
        let source = write_jpeg(source_dir.path(), "DJI_0024.JPG");
        let candidate = hash_file(&source).expect("hash");
        fs::write(dest_dir.path().join("DJI_0024.JPG"), b"one").expect("first");
        fs::write(dest_dir.path().join("DJI_0024 (2).JPG"), b"two").expect("second");

        let staged = stage_source(&candidate, dest_dir.path()).expect("stage");
        fs::remove_file(&source).expect("remove original before suffix retries");
        let (copy, _) =
            publish_first_free(staged, dest_dir.path(), "DJI_0024.JPG").expect("persist");
        assert_eq!(
            copy.dest.file_name().and_then(|name| name.to_str()),
            Some("DJI_0024 (3).JPG")
        );
    }

    #[test]
    fn move_without_replace_falls_back_when_hard_link_unsupported() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let dest_dir = tempfile::tempdir().expect("dest dir");
        let source = write_jpeg(source_dir.path(), "DJI_0031.JPG");
        let to = dest_dir.path().join("DJI_0031.JPG");
        let expected = fs::read(&source).expect("source bytes");
        // exFAT/SMB/cross-device: `hard_link` refuses for a reason other than
        // an existing destination.
        move_without_replace_with(&source, &to, |_, _| {
            Err(std::io::Error::other(
                "filesystem does not support hard links",
            ))
        })
        .expect("published by copy");

        assert_eq!(fs::read(&to).expect("published content"), expected);
        assert!(!source.exists(), "source only removed after publication");
        let leftovers: Vec<String> = fs::read_dir(dest_dir.path())
            .expect("dest dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            leftovers,
            vec!["DJI_0031.JPG"],
            "no .partial staging file may remain: {leftovers:?}"
        );
    }

    #[test]
    fn fallback_moves_preserve_same_stem_files_and_unrelated_partial() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("library");
        fs::create_dir(&target).expect("destination");
        let partial = target.join("flight.partial");
        fs::write(&partial, b"owned elsewhere").expect("existing partial");
        std::thread::scope(|scope| {
            for name in ["flight.jpg", "flight.dng"] {
                let source = dir.path().join(name);
                let dest = target.join(name);
                fs::write(&source, name).expect("source");
                scope.spawn(move || {
                    move_no_clobber_with(&source, &dest, |_, _| {
                        Err(io::ErrorKind::Unsupported.into())
                    })
                    .expect("copy fallback");
                    assert_eq!(fs::read_to_string(dest).expect("published"), name);
                    assert!(!source.exists());
                });
            }
        });
        assert_eq!(fs::read(&partial).expect("preserved"), b"owned elsewhere");
    }

    #[test]
    fn dangling_raw_sibling_is_reported_as_not_ready() {
        let db = test_db();
        let session_id = session(&db);
        let conn = db.lock().expect("db lock");
        let mut dng = image_row(session_id, "/lib/only.dng", "H");
        dng.format = Some("dng".to_string());
        dng.raw_sibling_id = Some(Uuid::new_v4());
        dng.analysis_ready = Some(true);
        insert_image(&conn, &dng).expect("dng row");

        let error = analysis_input(&conn, dng.id).expect_err("dangling sibling");
        assert!(matches!(
            error,
            ImportFailure::Import(ImportError::NotAnalysisReady { .. })
        ));
    }

    #[test]
    fn picked_folder_is_not_a_file() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let entries = scan_sources(
            &sources(&[source_dir.path().to_path_buf()]),
            false,
            &mut Vec::new(),
        );
        assert!(matches!(
            &entries[0],
            Err(RejectedFile {
                reason: ImportError::NotAFile { .. },
                ..
            })
        ));
    }

    #[test]
    fn sweep_skips_when_the_database_has_no_rows() {
        let library = tempfile::tempdir().expect("library");
        let images = library
            .path()
            .join("projects")
            .join("p1")
            .join("sessions")
            .join("s1")
            .join("images");
        fs::create_dir_all(&images).expect("layout");
        let stray = images.join("keep.JPG");
        fs::write(&stray, b"do not delete").expect("stray");
        // A file outside the layout must never be a candidate either.
        fs::write(library.path().join("notes.txt"), b"note").expect("note");

        let scopes = std::collections::HashSet::from([("p1".to_string(), "s1".to_string())]);
        let removed = cleanup_orphaned_copies_older_than(
            &[],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 0);
        assert!(stray.is_file());
        assert!(library.path().join("notes.txt").is_file());
    }

    #[test]
    fn sweep_never_touches_unrecorded_sessions() {
        let library = tempfile::tempdir().expect("library");
        let unknown_images = library
            .path()
            .join("projects")
            .join("other_p")
            .join("sessions")
            .join("other_s")
            .join("images");
        fs::create_dir_all(&unknown_images).expect("unknown layout");
        let unrecorded_file = unknown_images.join("DJI_9999.JPG");
        fs::write(&unrecorded_file, b"from another database").expect("unrecorded");

        // The connected database only knows about (p1, s1)
        let scopes = std::collections::HashSet::from([("p1".to_string(), "s1".to_string())]);
        let referenced = vec!["/some/referenced.jpg".to_string()];
        let removed = cleanup_orphaned_copies_older_than(
            &referenced,
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 0);
        assert!(unrecorded_file.is_file());
        assert!(!library.path().join(".trash").exists());
    }

    #[test]
    fn sweep_ignores_files_outside_the_session_layout() {
        let library = tempfile::tempdir().expect("library");
        fs::write(library.path().join("notes.txt"), b"note").expect("note");
        let removed = cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &std::collections::HashSet::new(),
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 0);
        assert!(library.path().join("notes.txt").is_file());
    }

    #[test]
    fn pair_insert_failure_removes_both_copies() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0030.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0030.DNG", 4000, 3000);

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");
        let jpeg_dest = dest_dir.join("DJI_0030.JPG");
        fs::write(&jpeg_dest, b"placeholder").expect("placeholder");
        let canonical = dunce::canonicalize(&jpeg_dest).expect("canonical");
        fs::remove_file(&jpeg_dest).expect("remove placeholder");
        {
            let conn = db.lock().expect("db lock");
            insert_image(
                &conn,
                &image_row(session_id, &canonical.display().to_string(), "other-hash"),
            )
            .expect("conflicting row");
        }

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg, dng]),
            false,
            |_, _, _| {},
        )
        .expect("import");
        assert!(report.imported_image_ids.is_empty());
        assert!(matches!(
            report.rejected.first().map(|file| &file.reason),
            Some(ImportError::RecordFailed { .. })
        ));
        assert!(!canonical.exists());
        assert!(!dest_dir.join("DJI_0030.DNG").exists());
        assert!(!dest_dir.join("DJI_0030 (2).JPG").exists());
        assert!(!dest_dir.join("DJI_0030 (2).DNG").exists());
    }

    /// Full pipeline: the JPEG of a stem pair is already in the project, so
    /// the planner flags the re-imported JPEG as a duplicate, but the DNG
    /// still links retroactively to the original JPEG row already in the
    /// session — it does not have to arrive in the same batch to be found.
    #[test]
    fn pair_with_jpeg_already_in_project_links_retroactively() {
        let first_dir = tempfile::tempdir().expect("first dir");
        let pair_dir = tempfile::tempdir().expect("pair dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        let jpeg_seed = write_jpeg(first_dir.path(), "DJI_0005.JPG");
        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg_seed]),
            false,
            |_, _, _| {},
        )
        .expect("jpeg-only import");
        assert_eq!(report.imported_image_ids.len(), 1);
        let jpeg_id = report.imported_image_ids[0].clone();

        // Same bytes, so the same content hash: the pair's JPEG re-imports
        // as a known duplicate and the DNG rides in for free.
        let jpeg_pair = write_jpeg(pair_dir.path(), "DJI_0005.JPG");
        let _ = jpeg_pair;
        write_dng(pair_dir.path(), "DJI_0005.DNG", 4000, 3000);
        let pair_report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[pair_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("pair import beside a known jpeg");

        assert_eq!(
            pair_report.imported_image_ids.len(),
            1,
            "only the dng imports"
        );
        assert_eq!(pair_report.duplicates.len(), 1);
        assert!(
            pair_report.duplicates[0]
                .source_path
                .ends_with("DJI_0005.JPG"),
            "the jpeg is the duplicate: {:?}",
            pair_report.duplicates[0]
        );
        assert!(
            pair_report.not_analysis_ready.is_empty(),
            "the dng links to the existing jpeg, so it is analysis-ready: {pair_report:?}"
        );
        assert!(pair_report.rejected.is_empty());

        // The recorded dng is linked to the pre-existing jpeg, and the jpeg
        // now points back at it; the library keeps the original jpeg and
        // now holds the dng copy.
        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        {
            let conn = db.lock().expect("db lock");
            let rows =
                crate::modules::module_01::get_images_by_session(&conn, session_id).expect("rows");
            assert_eq!(rows.len(), 2);
            let dng_row = rows
                .iter()
                .find(|row| row.file_path.ends_with("DJI_0005.DNG"))
                .expect("dng row");
            assert_eq!(
                dng_row.raw_sibling_id,
                Some(Uuid::parse_str(&jpeg_id).expect("jpeg id")),
                "the dng links to the jpeg from the earlier import"
            );
            assert_eq!(dng_row.analysis_ready, Some(true));
            let jpeg_row = rows
                .iter()
                .find(|row| row.id.to_string() == jpeg_id)
                .expect("jpeg row");
            assert_eq!(
                jpeg_row.raw_sibling_id,
                Some(dng_row.id),
                "the pre-existing jpeg points back at the new dng"
            );
        }
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        let mut leftover: Vec<String> = fs::read_dir(&dest_dir)
            .expect("session folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        leftover.sort();
        assert_eq!(
            leftover,
            vec!["DJI_0005.DNG".to_string(), "DJI_0005.JPG".to_string()],
            "the dng copy landed beside the original: {leftover:?}"
        );
    }

    /// The symmetric case: a standalone DNG is already in the project, and a
    /// later, separate import brings in its matching-stem JPEG. The JPEG
    /// links back to the existing DNG, flipping the DNG's `analysis_ready`
    /// from `false` to `true`.
    #[test]
    fn dng_already_in_project_links_retroactively_to_a_later_jpeg() {
        let dng_dir = tempfile::tempdir().expect("dng dir");
        let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        write_dng(dng_dir.path(), "DJI_0007.DNG", 4000, 3000);
        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[dng_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("dng-only import");
        assert_eq!(report.imported_image_ids.len(), 1);
        let dng_id = report.imported_image_ids[0].clone();
        assert_eq!(report.not_analysis_ready, vec![dng_id.clone()]);

        write_jpeg(jpeg_dir.path(), "DJI_0007.JPG");
        let jpeg_report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("jpeg import beside a known dng");

        assert_eq!(jpeg_report.imported_image_ids.len(), 1);
        assert!(jpeg_report.not_analysis_ready.is_empty());
        assert!(jpeg_report.duplicates.is_empty());
        assert!(jpeg_report.rejected.is_empty());

        let conn = db.lock().expect("db lock");
        let dng_row =
            crate::modules::module_01::get_image(&conn, Uuid::parse_str(&dng_id).expect("dng id"))
                .expect("dng row");
        assert_eq!(
            dng_row.raw_sibling_id,
            Some(Uuid::parse_str(&jpeg_report.imported_image_ids[0]).expect("jpeg id")),
            "the pre-existing dng links to the new jpeg"
        );
        assert_eq!(
            dng_row.analysis_ready,
            Some(true),
            "retroactively linking flips the dng's analysis_ready to true"
        );
    }

    /// An ambiguous stem across batches — two existing DNGs already share
    /// the new JPEG's stem — must not guess. The JPEG imports standalone,
    /// same as the in-batch ambiguity guard in `pair_raw_siblings`.
    #[test]
    fn retroactive_linking_skips_an_ambiguous_stem() {
        let dng_dir = tempfile::tempdir().expect("dng dir");
        let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        // Same stem, two separate imports into the same session (different
        // dimensions/bytes so neither trips the content-hash duplicate
        // check), so the lookup — scoped per session — sees both as
        // unpaired candidates for the jpeg's stem.
        write_dng(dng_dir.path(), "DJI_0009.DNG", 4000, 3000);
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[dng_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("first dng import");

        let dng_dir_2 = tempfile::tempdir().expect("second dng dir");
        write_dng(dng_dir_2.path(), "DJI_0009.DNG", 4001, 3001);
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[dng_dir_2.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("second dng import");

        write_jpeg(jpeg_dir.path(), "DJI_0009.JPG");
        let jpeg_report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("jpeg import");

        assert_eq!(jpeg_report.imported_image_ids.len(), 1);
        let conn = db.lock().expect("db lock");
        let jpeg_row = crate::modules::module_01::get_image(
            &conn,
            Uuid::parse_str(&jpeg_report.imported_image_ids[0]).expect("jpeg id"),
        )
        .expect("jpeg row");
        assert_eq!(
            jpeg_row.raw_sibling_id, None,
            "two same-stem dngs make the stem ambiguous; the jpeg must not guess"
        );
    }

    /// An ambiguous stem *within the current batch* — `A.JPG` and `A.jpeg`
    /// imported together, same as `pair_raw_siblings`'s own ambiguity test —
    /// must not let the retroactive fallback guess which one an existing
    /// `A.DNG` belongs to. Before this guard, whichever of the two the loop
    /// reached first would silently claim the DNG.
    #[test]
    fn retroactive_linking_skips_a_stem_ambiguous_within_the_batch() {
        let dng_dir = tempfile::tempdir().expect("dng dir");
        let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        write_dng(dng_dir.path(), "DJI_0011.DNG", 4000, 3000);
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[dng_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("dng import");

        write_jpeg_seeded(jpeg_dir.path(), "DJI_0011.JPG", 1);
        write_jpeg_seeded(jpeg_dir.path(), "DJI_0011.jpeg", 2);
        let jpeg_report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[jpeg_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("ambiguous jpeg pair import");

        assert_eq!(jpeg_report.imported_image_ids.len(), 2);
        let conn = db.lock().expect("db lock");
        for id in &jpeg_report.imported_image_ids {
            let row =
                crate::modules::module_01::get_image(&conn, Uuid::parse_str(id).expect("jpeg id"))
                    .expect("jpeg row");
            assert_eq!(
                row.raw_sibling_id, None,
                "two same-stem jpegs in one batch are ambiguous; neither may claim the dng"
            );
        }
    }

    /// Insert-time race: the planner approved both halves, but between the
    /// hash snapshot and the insert the JPEG's content got into the image
    /// table. The duplicate must be reported and the DNG rescued alone.
    #[test]
    fn pair_survivor_is_imported_when_jpeg_becomes_duplicate_at_insert() {
        pair_survivor_case(PairSide::Jpeg);
    }

    /// Mirror of the above: the DNG loses the race. The JPEG survives and
    /// stays analysis-ready.
    #[test]
    fn pair_survivor_is_imported_when_dng_becomes_duplicate_at_insert() {
        pair_survivor_case(PairSide::Dng);
    }

    #[derive(Clone, Copy)]
    enum PairSide {
        Jpeg,
        Dng,
    }

    fn pair_survivor_case(lossing_side: PairSide) {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let jpeg = write_jpeg(source_dir.path(), "DJI_0009.JPG");
        let dng = write_dng(source_dir.path(), "DJI_0009.DNG", 4000, 3000);

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        fs::create_dir_all(&dest_dir).expect("dest dir");

        let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
        let dng_candidate = hash_file(&dng).expect("hash dng");
        let (losing, losing_name): (&ImportCandidate, &str) = match lossing_side {
            PairSide::Jpeg => (&jpeg_candidate, "DJI_0009.JPG"),
            PairSide::Dng => (&dng_candidate, "DJI_0009.DNG"),
        };
        // The raced row carries exactly the losing half's content hash.
        {
            let conn = db.lock().expect("db lock");
            insert_image(
                &conn,
                &image_row(
                    session_id,
                    "/elsewhere/already-there.jpg",
                    &losing.content_hash.0,
                ),
            )
            .expect("racing row in place");
        }

        let outcomes = ImportScope {
            db: &db,
            dest_dir: &dest_dir,
            session_id,
        }
        .pair(&jpeg_candidate, &dng_candidate);
        let duplicate = outcomes
            .iter()
            .find_map(|outcome| match outcome {
                CandidateOutcome::Duplicate { flag, .. } => Some(flag),
                _ => None,
            })
            .expect("one half is reported as duplicate");
        assert!(
            duplicate.source_path.ends_with(losing_name),
            "the {} is the duplicate: {:?}",
            losing_name,
            duplicate
        );
        let imported = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                CandidateOutcome::Imported(file) => Some(file),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(imported.len(), 1);
        match lossing_side {
            // DNG survived but is no longer analysable without its pair.
            PairSide::Jpeg => assert!(
                imported[0].not_analysis_ready,
                "rescued dng alone must be not-analysis-ready"
            ),
            PairSide::Dng => assert!(
                !imported[0].not_analysis_ready,
                "rescued jpeg is analysis-ready by itself"
            ),
        }
        // No half-written copies: the losing file was cleaned up, the
        // survivor is a real copy in the session folder.
        let on_disk: Vec<String> = fs::read_dir(&dest_dir)
            .expect("session folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        match lossing_side {
            PairSide::Jpeg => assert_eq!(
                on_disk,
                vec!["DJI_0009.DNG".to_string()],
                "only the rescued dng remains: {on_disk:?}"
            ),
            PairSide::Dng => assert_eq!(
                on_disk,
                vec!["DJI_0009.JPG".to_string()],
                "only the rescued jpeg remains: {on_disk:?}"
            ),
        }
    }

    #[test]
    fn folder_import_reports_skipped_subtrees_even_without_candidates() {
        let source = tempfile::tempdir().expect("source");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let deep = source.path().join("1/2/3/4/5/6");
        fs::create_dir_all(&deep).expect("deep subtree");
        write_jpeg(&deep, "hidden-by-depth.jpg");
        let absent = source.path().join("removed");
        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source.path().to_owned(), absent.clone()]),
            true,
            |_, _, _| {},
        )
        .expect("scan report");
        assert!(report.imported_image_ids.is_empty());
        assert_eq!(report.warnings.len(), 2);
        assert_eq!(report.warnings[0].source_path, deep.display().to_string());
        assert_eq!(report.warnings[1].source_path, absent.display().to_string());
    }

    #[test]
    fn metadata_error_is_reported_while_untagged_and_damaged_images_are_kept() {
        let source = tempfile::tempdir().expect("source");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let good = write_jpeg(source.path(), "untagged.jpg");
        let bad = source.path().join("damaged.jpg");
        fs::write(&bad, [0xff, 0xd8, 0xff, 0xd9]).expect("truncated JPEG");
        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[good, bad.clone()]),
            false,
            |_, _, _| {},
        )
        .expect("report");
        assert_eq!(report.imported_image_ids.len(), 2);
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].source_path, bad.display().to_string());
        assert_eq!(report.warnings[0].reason, "MALFORMED_EXIF");
    }

    #[test]
    fn folder_scan_ignores_other_extensions() {
        let source_dir = tempfile::tempdir().expect("source dir");
        write_jpeg(source_dir.path(), "keep.JPG");
        write_dng(source_dir.path(), "keep.DNG", 10, 10);
        fs::write(source_dir.path().join("notes.txt"), b"ignore me").expect("txt");

        let entries = scan_sources(
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            &mut Vec::new(),
        );
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(Result::is_ok));
    }

    #[test]
    fn folder_scan_walks_subfolders() {
        let source_dir = tempfile::tempdir().expect("source dir");
        write_jpeg(source_dir.path(), "top.JPG");
        let nested = source_dir.path().join("DCIM").join("100MEDIA");
        fs::create_dir_all(&nested).expect("nested");
        write_jpeg(&nested, "DJI_0001.JPG");
        write_dng(&nested, "DJI_0001.DNG", 10, 10);
        fs::write(nested.join("notes.txt"), b"ignore me").expect("txt");
        // Camera-style cards drop a `.trash` or other hidden dir; skip it.
        let hidden = source_dir.path().join(".trash");
        fs::create_dir_all(&hidden).expect("hidden");
        write_jpeg(&hidden, "old.JPG");

        let entries = scan_sources(
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            &mut Vec::new(),
        );
        assert_eq!(
            entries.len(),
            3,
            "the top-level image and the nested pair all import"
        );
        assert!(entries.iter().all(Result::is_ok));
    }

    #[test]
    fn nested_folder_with_duplicate_file_names_imports_with_suffixes() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);

        let sub1 = source_dir.path().join("sub1");
        let sub2 = source_dir.path().join("sub2");
        fs::create_dir_all(&sub1).expect("sub1");
        fs::create_dir_all(&sub2).expect("sub2");

        // Same file name in different subfolders, but distinct content seeds so
        // they are not rejected as content duplicates.
        write_jpeg_seeded(&sub1, "DJI_0001.JPG", 1);
        write_jpeg_seeded(&sub2, "DJI_0001.JPG", 2);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("import");

        assert_eq!(report.imported_image_ids.len(), 2, "both files import");
        assert!(
            report.duplicates.is_empty(),
            "distinct bytes are not duplicates"
        );

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        let mut on_disk: Vec<String> = fs::read_dir(&dest_dir)
            .expect("session folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        on_disk.sort();
        assert_eq!(
            on_disk,
            vec!["DJI_0001 (2).JPG".to_string(), "DJI_0001.JPG".to_string()],
            "the second same-named file gets a suffix: {on_disk:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn folder_scan_includes_symlinked_image_files_and_skips_symlinked_directories() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let outside_dir = tempfile::tempdir().expect("outside dir");

        // A real file outside, symlinked into source_dir
        let real_file = write_jpeg(outside_dir.path(), "real.JPG");
        let symlinked_file = source_dir.path().join("symlinked.JPG");
        std::os::unix::fs::symlink(&real_file, &symlinked_file).expect("symlink file");

        // A directory outside, symlinked into source_dir (must not be traversed)
        let outside_sub = outside_dir.path().join("sub");
        fs::create_dir_all(&outside_sub).expect("outside sub");
        write_jpeg(&outside_sub, "should_be_skipped.JPG");
        let symlinked_dir = source_dir.path().join("symdir");
        std::os::unix::fs::symlink(&outside_sub, &symlinked_dir).expect("symlink dir");

        let entries = scan_sources(
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            &mut Vec::new(),
        );
        assert_eq!(
            entries.len(),
            1,
            "symlinked file is included, but symlinked directory is skipped"
        );
        assert!(entries[0]
            .as_ref()
            .unwrap()
            .source_path
            .ends_with("symlinked.JPG"));
    }

    #[test]
    fn import_warms_the_list_thumbnail_cache_in_the_background() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        // Distinct content (the plain helper writes identical bytes for every
        // name, which the planner would correctly dedupe as a duplicate).
        write_jpeg_seeded(source_dir.path(), "DJI_0001.JPG", 1);
        write_jpeg_seeded(source_dir.path(), "DJI_0002.JPG", 2);

        let report = run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source_dir.path().to_path_buf()]),
            true,
            |_, _, _| {},
        )
        .expect("import");
        assert_eq!(report.imported_image_ids.len(), 2);

        // The warm-up runs on a detached thread, so the cache is awaited
        // rather than assumed present the moment the import returns.
        let thumbs = library.path().join(".thumbs");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let count = fs::read_dir(&thumbs).map(Iterator::count).unwrap_or(0);
            if count == 2 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the background warm-up wrote {count} of 2 thumbnails"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn warm_imported_thumbnails_caches_every_destination() {
        let cache = tempfile::tempdir().expect("cache");
        let first = tempfile::tempdir().expect("first");
        let second = tempfile::tempdir().expect("second");
        let a = write_jpeg_seeded(first.path(), "a.JPG", 1);
        let b = write_jpeg_seeded(second.path(), "b.JPG", 2);

        warm_imported_thumbnails(vec![a, b], cache.path().to_path_buf());

        assert_eq!(
            fs::read_dir(cache.path()).expect("cache dir").count(),
            2,
            "one cached thumbnail per warmed destination"
        );
    }

    #[test]
    fn picked_non_image_is_rejected_before_being_read() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let video = source_dir.path().join("flight.mp4");
        fs::write(&video, b"not an image").expect("video");

        let entries = scan_sources(&sources(&[video]), false, &mut Vec::new());
        assert_eq!(entries.len(), 1);
        match &entries[0] {
            Err(RejectedFile {
                reason: ImportError::UnsupportedFormat { .. },
                ..
            }) => {}
            other => panic!("expected UnsupportedFormat, got {other:?}"),
        }
    }

    /// Every file under `<library_root>/.trash/`, for layout assertions.
    fn trash_files(library_root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let Ok(root) = fs::read_dir(library_root.join(".trash")) else {
            return out;
        };
        let mut stack: Vec<PathBuf> = root.flatten().map(|entry| entry.path()).collect();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                if let Ok(entries) = fs::read_dir(&path) {
                    stack.extend(entries.flatten().map(|entry| entry.path()));
                }
            } else {
                out.push(path);
            }
        }
        out.sort();
        out
    }

    #[test]
    fn orphan_sweep_keeps_rows_and_deletes_unreferenced_copies() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0008.JPG");
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        let stray = dest_dir.join("stray.JPG");
        fs::write(&stray, b"ownerless").expect("stray");

        let conn = db.lock().expect("db lock");
        let paths =
            crate::modules::module_01::flight_session::all_image_paths(&conn).expect("paths");
        let scopes =
            crate::modules::module_01::flight_session::known_session_scopes(&conn).expect("scopes");
        let removed = cleanup_orphaned_copies_older_than(
            &paths,
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 1);
        assert!(!stray.exists());
        // Verify the orphan was moved into .trash rather than permanently
        // deleted, keeping its session-relative path inside one batch folder.
        assert!(library.path().join(".trash").is_dir());
        let trashed = trash_files(library.path());
        assert_eq!(trashed.len(), 1);
        let relative = trashed[0]
            .strip_prefix(library.path())
            .expect("relative to library root");
        assert!(
            relative.to_string_lossy().ends_with("images/stray.JPG"),
            "orphan must keep its session-relative path: {relative:?}"
        );
        assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
        let stored = get_images_by_session(&conn, session_id).unwrap();
        assert!(Path::new(&stored[0].file_path).is_file());
    }

    #[test]
    fn sweep_trashes_two_same_named_orphans_without_overwrite() {
        let library = tempfile::tempdir().expect("library");
        // Drone folders repeat the same file names in every session, so two
        // known sessions can hold identically named orphans with different
        // contents. Neither copy may overwrite the other in `.trash`.
        let layouts = [
            (
                ("p1".to_string(), "s1".to_string()),
                b"first one".as_slice(),
            ),
            (
                ("p2".to_string(), "s2".to_string()),
                b"second two".as_slice(),
            ),
        ];
        let mut orphans = Vec::new();
        for ((project, session), content) in &layouts {
            let images = library
                .path()
                .join("projects")
                .join(project)
                .join("sessions")
                .join(session)
                .join("images");
            fs::create_dir_all(&images).expect("layout");
            let orphan = images.join("DJI_0001.JPG");
            fs::write(&orphan, content).expect("orphan");
            orphans.push(orphan);
        }

        let scopes = std::collections::HashSet::from([
            ("p1".to_string(), "s1".to_string()),
            ("p2".to_string(), "s2".to_string()),
        ]);
        let removed = cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 2);

        let trashed = trash_files(library.path());
        // One sweep batch, two files, both copies intact, same names kept.
        let batches: std::collections::HashSet<_> = trashed
            .iter()
            .filter_map(|path| path.strip_prefix(library.path().join(".trash")).ok())
            .map(|rel| rel.iter().next().map(|component| component.to_os_string()))
            .collect();
        assert_eq!(batches.len(), 1, "one batch folder per sweep");
        assert_eq!(
            trashed
                .iter()
                .filter(
                    |path| path.file_name().and_then(|name| name.to_str()) == Some("DJI_0001.JPG")
                )
                .count(),
            2
        );
        let mut contents: Vec<String> = trashed
            .iter()
            .map(|path| fs::read_to_string(path).expect("content"))
            .collect();
        contents.sort();
        assert_eq!(contents, ["first one", "second two"]);
        assert!(orphans.iter().all(|path| !path.exists()));
    }

    #[test]
    fn trash_keeps_session_relative_path() {
        let library = tempfile::tempdir().expect("library");
        let images = library
            .path()
            .join("projects")
            .join("px")
            .join("sessions")
            .join("sx")
            .join("images");
        fs::create_dir_all(&images).expect("layout");
        let orphan = images.join("DJI_0002.JPG");
        fs::write(&orphan, b"wanderer").expect("orphan");

        let scopes = std::collections::HashSet::from([("px".to_string(), "sx".to_string())]);
        let removed = cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 1);
        let trashed = trash_files(library.path());
        assert_eq!(trashed.len(), 1);
        let relative = trashed[0]
            .strip_prefix(library.path())
            .expect("relative to library root");
        assert!(
            relative
                .to_string_lossy()
                .ends_with("sessions/sx/images/DJI_0002.JPG"),
            "orphan keeps its session-relative path: {relative:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn trash_move_failure_leaves_source_and_no_partial_copy() {
        use std::os::unix::fs::PermissionsExt;
        let library = tempfile::tempdir().expect("library");
        let images = library
            .path()
            .join("projects")
            .join("px")
            .join("sessions")
            .join("sx")
            .join("images");
        fs::create_dir_all(&images).expect("layout");
        let orphan = images.join("DJI_0003.JPG");
        fs::write(&orphan, b"stuck").expect("orphan");
        // Read-only parent: the source can be linked elsewhere, but the final
        // `remove_file` must fail — the worst move outcome there is.
        fs::set_permissions(&images, std::fs::Permissions::from_mode(0o555)).expect("freeze");

        let scopes = std::collections::HashSet::from([("px".to_string(), "sx".to_string())]);
        let removed = cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );
        assert_eq!(removed, 0, "the move failed and nothing was counted");
        assert!(orphan.is_file(), "the source survived untouched");
        assert!(
            trash_files(library.path()).is_empty(),
            "no half-moved or partial file may be left in the trash"
        );

        fs::set_permissions(&images, std::fs::Permissions::from_mode(0o755)).expect("thaw");
    }

    #[test]
    fn trash_batches_older_than_retention_are_purged() {
        let library = tempfile::tempdir().expect("library");
        let ancient = library.path().join(".trash").join("1000000-ancient");
        fs::create_dir_all(&ancient).expect("ancient batch");
        fs::write(ancient.join("orphan.JPG"), b"old copy").expect("file");
        let scopes = std::collections::HashSet::new();

        cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );

        assert!(!ancient.exists(), "retention purged the ancient batch");
    }

    #[test]
    fn recent_trash_batches_are_kept() {
        let library = tempfile::tempdir().expect("library");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let fresh = library.path().join(".trash").join(format!("{now}-123"));
        fs::create_dir_all(&fresh).expect("fresh batch");
        let treasure = fresh.join("recoverable.JPG");
        fs::write(&treasure, b"recent copy").expect("file");
        let scopes = std::collections::HashSet::new();

        cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );

        assert!(
            treasure.is_file(),
            "a batch inside the retention window survives the sweep"
        );
    }

    #[test]
    fn non_batch_entries_in_trash_are_ignored() {
        let library = tempfile::tempdir().expect("library");
        fs::create_dir_all(library.path().join(".trash")).expect("trash");
        // A stray file in .trash is not a batch folder: leave it alone.
        let stray = library.path().join(".trash").join("keep-me.txt");
        fs::write(&stray, b"not ours").expect("stray");
        // A batch-like name that parses is treated as a batch and must survive
        // if it is recent enough.
        let folder = library.path().join(".trash").join("notes-1");
        fs::create_dir_all(&folder).expect("random folder");
        let scopes = std::collections::HashSet::new();

        cleanup_orphaned_copies_older_than(
            &["/some/referenced.jpg".to_string()],
            &scopes,
            library.path(),
            std::time::Duration::ZERO,
        );

        assert!(stray.is_file());
        assert!(folder.is_dir(), "recent parseable batch is kept");
    }

    #[test]
    fn removing_session_files_deletes_copies_and_empty_folders() {
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0009.JPG");
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let project_dir = library.path().join("projects").join(project_id.to_string());
        assert!(remove_session_files(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string()
        ));
        assert!(!project_dir.exists());
        // The library root itself is never removed.
        assert!(library.path().is_dir());
    }

    #[test]
    fn rescue_fallback_reports_remaining_files() {
        let library = tempfile::tempdir().expect("library");
        let images = session_images_dir(library.path(), "p", "s");
        let batch = library.path().join(".trash/batch");
        let dest = batch.join("p/sessions/s/images");
        fs::create_dir_all(&dest).expect("trash folder");
        fs::write(dest.join("kept"), b"existing").expect("force rename fallback");
        fs::create_dir_all(images.join("nested")).expect("nested images");
        fs::write(images.join("nested/a.jpg"), b"rescued").expect("image");
        fs::write(images.join("b.jpg"), b"blocked").expect("second image");
        fs::create_dir_all(dest.join("b.jpg")).expect("occupied");
        // Block publication by replacing the nested target directory with a file.
        fs::write(dest.join("nested"), b"occupied").expect("collision");
        assert!(!rescue_session_into(library.path(), "p", "s", &batch));
        assert!(images.join("nested/a.jpg").exists());
        assert!(!images.join("b.jpg").exists());
        fs::remove_file(dest.join("nested")).expect("unblock");
        assert!(rescue_session_into(library.path(), "p", "s", &batch));
        assert!(!images.exists());
        assert_eq!(
            fs::read(dest.join("nested/a.jpg")).expect("rescued"),
            b"rescued"
        );
    }

    #[cfg(unix)]
    #[test]
    fn delete_session_moves_folder_to_trash_when_remove_fails() {
        use std::os::unix::fs::PermissionsExt;
        let source_dir = tempfile::tempdir().expect("source dir");
        let library = tempfile::tempdir().expect("library");
        let db = test_db();
        let session_id = session(&db);
        let source = write_jpeg(source_dir.path(), "DJI_0010.JPG");
        run_import(
            &db,
            library.path(),
            session_id,
            &sources(&[source]),
            false,
            |_, _, _| {},
        )
        .expect("import");

        let project_id = {
            let conn = db.lock().expect("db lock");
            crate::modules::module_01::get_session(&conn, session_id)
                .unwrap()
                .project_id
        };
        let dest_dir = session_images_dir(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string(),
        );
        // A read-only subfolder makes remove_dir_all fail part-way, leaving
        // the session folder empty-ish but the folder itself still writable.
        // Once the rows are gone the sweep never revisits this folder, so
        // without the rescue these files would be unreachable forever.
        let locked_sub = dest_dir.join("locked");
        fs::create_dir_all(&locked_sub).expect("sub folder");
        let locked_file = locked_sub.join("DJI_0001.JPG");
        fs::write(&locked_file, b"locked away").expect("file");
        fs::set_permissions(&locked_sub, std::fs::Permissions::from_mode(0o555))
            .expect("freeze sub folder");
        assert!(
            !remove_session_files(
                library.path(),
                &project_id.to_string(),
                &session_id.to_string()
            ),
            "the removal must fail for this scenario to exist"
        );

        // The rescue: the whole images folder moves into the current .trash
        // batch (rename succeeds because the folder itself is writable).
        assert!(trash_session_folder(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string()
        ));
        let trashed = trash_files(library.path());
        assert!(!dest_dir.exists(), "emptied folder chain is pruned");
        assert!(
            trashed.iter().any(|path| path
                .to_string_lossy()
                .ends_with("images/locked/DJI_0001.JPG")),
            "rescued folder keeps its session-relative layout: {trashed:?}"
        );
        let rescued = trashed
            .iter()
            .find(|path| path.file_name().and_then(|name| name.to_str()) == Some("DJI_0001.JPG"))
            .expect("rescued file present");
        assert_eq!(fs::read(rescued).expect("content"), b"locked away");

        // Restore so the temp file cleanup can remove the frozen folder too.
        let rescued_parent = rescued.parent().expect("rescued sub folder");
        fs::set_permissions(rescued_parent, std::fs::Permissions::from_mode(0o755))
            .expect("thaw sub folder");
    }

    #[test]
    fn session_dir_is_pure_and_nested() {
        let dir = session_images_dir(Path::new("/library"), "p1", "s1");
        assert_eq!(
            dir,
            PathBuf::from("/library/projects/p1/sessions/s1/images")
        );
    }

    #[test]
    fn legacy_dng_row_is_not_analysis_ready() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        let session = create_session(
            &conn,
            crate::modules::module_01::create_project(&conn, "Test Project".to_string(), None)
                .expect("project")
                .id,
            None,
        )
        .expect("session");
        let legacy = Image {
            id: Uuid::new_v4(),
            session_id: session.id,
            file_path: "/originals/DJI.DNG".to_string(),
            location_lat: None,
            location_lon: None,
            captured_at: None,
            gps_altitude_m: None,
            width: None,
            height: None,
            format: Some("dng".to_string()),
            make: None,
            camera_model: None,
            source_path: None,
            content_hash: None,
            file_size: None,
            raw_sibling_id: None,
            analysis_ready: None,
            blur_score: None,
            is_blurry: None,
            heading_deg: None,
        };
        insert_image(&conn, &legacy).expect("legacy row");
        assert!(matches!(
            analysis_input(&conn, legacy.id),
            Err(ImportFailure::Import(ImportError::NotAnalysisReady { .. }))
        ));
        assert_eq!(session.status, SessionStatus::Active);
    }

    #[test]
    fn metadata_merge_fills_only_missing_fields() {
        let mut jpeg = ImageMetadata {
            format: Some(ImageFormat::Jpeg),
            width: Some(640),
            ..ImageMetadata::default()
        };
        let dng = ImageMetadata {
            format: Some(ImageFormat::Dng),
            width: Some(4000),
            height: Some(3000),
            gps_latitude: Some(-7.5),
            ..ImageMetadata::default()
        };
        fill_missing(&mut jpeg, &dng);
        assert_eq!(jpeg.width, Some(640), "present values are kept");
        assert_eq!(jpeg.height, Some(3000));
        assert_eq!(jpeg.gps_latitude, Some(-7.5));
        assert_eq!(jpeg.format, Some(ImageFormat::Jpeg));
    }
}
