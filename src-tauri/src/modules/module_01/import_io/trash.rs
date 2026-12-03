//! Batched trash, orphan sweeps, and no-clobber moves.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use super::{publish::suffixed_name, session_images_dir};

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
pub(super) fn trash_orphan(path: &Path, library_root: &Path, batch: &Path) -> std::io::Result<()> {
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
pub(super) const TRASH_MAX_SUFFIX: u32 = 1000;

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
pub(super) const TRASH_RETENTION: std::time::Duration =
    std::time::Duration::from_secs(30 * 24 * 60 * 60);

/// Removes `.trash` batch folders whose timestamps are older than
/// [`TRASH_RETENTION`].
///
/// Only folders named `<secs>-<...>` are treated as batch folders; anything
/// else a user (or another tool) left in `.trash` is ignored.
pub(super) fn purge_old_trash_batches(library_root: &Path, now: std::time::SystemTime) {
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
pub(super) fn move_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    move_no_clobber_with(from, to, |from, to| fs::hard_link(from, to))
}

pub(super) fn move_no_clobber_with(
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
pub(super) fn remove_source_and_unlink_target_on_failure(
    from: &Path,
    to: &Path,
) -> std::io::Result<()> {
    match fs::remove_file(from) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(to);
            Err(err)
        }
    }
}

/// The `(project_id, session_id)` a library path belongs to.
pub(super) fn scope_of(path: &Path, library_root: &Path) -> Option<(String, String)> {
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

pub(super) fn rescue_session_into(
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
pub(super) fn rescue_directory(dir: &Path, library_root: &Path, batch: &Path) -> bool {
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
pub(super) fn library_image_files(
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
pub(super) fn is_layout_id(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

/// The comparison form of a path: canonical when possible, else absolute.
pub(super) fn normalize_path(path: &Path) -> String {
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
pub(super) fn prune_session_layout_dirs(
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
