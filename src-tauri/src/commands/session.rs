use std::path::Path;

use tauri::Manager;
use uuid::Uuid;

use crate::commands::background_tasks::spawn_blur_tasks;
use crate::models::{Image, Session, SessionStatus};
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::orm::SessionStore;
use crate::modules::module_01::{self as blur_queue, import_io, thumbnail};
use crate::plugin_manager::error::CommandError;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> CommandError {
    SessionError::LockPoisoned(e.to_string()).into()
}

fn join_err(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("the background task stopped unexpectedly: {e}"),
    }
}

/// Creates a new, empty session (no images assigned yet).
#[tauri::command]
pub fn create_session(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
    name: Option<String>,
) -> Result<Session, CommandError> {
    Ok(store.create_session(project_id, name)?)
}

/// Fetches a single session by id.
#[tauri::command]
pub fn get_session(
    store: tauri::State<SessionStore>,
    session_id: Uuid,
) -> Result<Session, CommandError> {
    Ok(store.get_session(session_id)?)
}

/// Lists every session belonging to a project.
#[tauri::command]
pub fn get_sessions_by_project(
    store: tauri::State<SessionStore>,
    project_id: Uuid,
) -> Result<Vec<Session>, CommandError> {
    Ok(store.get_sessions_by_project(project_id)?)
}

/// Overwrites a session's auto-generated name with a user-provided one.
#[tauri::command]
pub fn update_session_name(
    store: tauri::State<SessionStore>,
    session_id: Uuid,
    new_name: String,
) -> Result<Session, CommandError> {
    Ok(store.update_session_name(session_id, new_name)?)
}

/// Transitions a session between `active` and `archived`.
#[tauri::command]
pub fn update_session_status(
    store: tauri::State<SessionStore>,
    session_id: Uuid,
    status: SessionStatus,
) -> Result<Session, CommandError> {
    Ok(store.update_session_status(session_id, status)?)
}

/// Reads EXIF and XMP from the file a stored image points at.
///
/// The image row only keeps a subset (location, time, size, camera). Exposure
/// and DJI flight tags stay in the file, so the metadata panel asks for them
/// here instead of pretending the missing columns were read and found empty.
/// Read-only: the row and the file are left as they are.
///
/// # Errors
///
/// `IMAGE_NOT_FOUND` for an unknown id, and the extractor's codes
/// (`IO_ERROR`, `UNSUPPORTED_FORMAT`, `MAGIC_MISMATCH`) when the file cannot
/// be read.
#[tauri::command]
pub async fn get_image_metadata(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    image_id: Uuid,
) -> Result<crate::models::ImageMetadata, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        get_image_metadata_impl(&app, &handle.state::<SessionStore>(), image_id)
    })
    .await
    .map_err(join_err)?
}

/// Testable core of [`get_image_metadata`].
pub(crate) fn get_image_metadata_impl(
    state: &AppState,
    store: &SessionStore,
    image_id: Uuid,
) -> Result<crate::models::ImageMetadata, CommandError> {
    let path = {
        let _guard = state.db.lock().map_err(lock_err)?;
        store.get_image(image_id)?.file_path
    };
    Ok(crate::modules::module_01::metadata_extractor::extract_metadata(Path::new(&path))?)
}

/// Lists the images stored in a session, including the metadata import recorded.
#[tauri::command]
pub fn get_images_by_session(
    state: tauri::State<AppState>,
    store: tauri::State<SessionStore>,
    session_id: Uuid,
) -> Result<Vec<Image>, CommandError> {
    get_images_by_session_impl(&state, &store, session_id)
}

pub(super) fn get_images_by_session_impl(
    state: &AppState,
    store: &SessionStore,
    session_id: Uuid,
) -> Result<Vec<Image>, CommandError> {
    // A move holds this lock between relocating the file and updating its row.
    let _guard = state.db.lock().map_err(lock_err)?;
    Ok(store.get_images_by_session(session_id)?)
}

/// Called when the user uploads an image and picks an existing session.
#[tauri::command]
pub fn assign_image_to_session(
    handle: tauri::AppHandle,
    state: tauri::State<AppState>,
    store: tauri::State<SessionStore>,
    session_id: Uuid,
    image_id: Uuid,
) -> Result<(), CommandError> {
    let guard = state.db.lock().map_err(lock_err)?;
    let previous = store.get_image(image_id)?.session_id;
    store.assign_image_to_session(session_id, image_id)?;
    drop(guard);
    let sessions = if previous == session_id {
        vec![session_id]
    } else {
        vec![previous, session_id]
    };
    spawn_blur_tasks(&handle, sessions);
    Ok(())
}

/// Recomputes date_start/date_end from the EXIF captured_at of every image
/// in this session. Called whenever an image is added to or removed from it.
#[tauri::command]
pub fn recalculate_session_date_range(
    state: tauri::State<AppState>,
    store: tauri::State<SessionStore>,
    session_id: Uuid,
) -> Result<(), CommandError> {
    let _guard = state.db.lock().map_err(lock_err)?;
    Ok(store.recalculate_session_date_range(session_id)?)
}

/// Deletes a session, its image rows, and the copies it imported.
///
/// Cascade is the decided behaviour: a session only owns the copies it
/// imported. Because that is destructive, `confirm` must be `true`; the UI
/// asks the user first, and the command refuses without it
/// (`CONFIRMATION_REQUIRED`) rather than deleting on a stray call.
///
/// The rows are deleted first: if removing the folder fails, the library
/// holds an orphan rather than the UI holding a session that points at
/// deleted files. Unremovable files are then moved into `.trash/` so the user
/// can still undo; only when even that fails does the UI need to tell the
/// user a few copies remain on disk unreachable by the app.
#[tauri::command]
pub fn delete_session(
    state: tauri::State<AppState>,
    store: tauri::State<SessionStore>,
    session_id: Uuid,
    confirm: bool,
) -> Result<DeleteOutcome, CommandError> {
    delete_session_impl(&state, &store, session_id, confirm)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteOutcome {
    /// `true` when some copied files could not be removed or rescued into
    /// `.trash/` and remain on disk under the session's folder. The UI
    /// should surface this to the user.
    pub files_left: bool,
}

/// Testable core of [`delete_session`]: identical behaviour against an owned
/// [`AppState`], without Tauri plumbing.
pub(crate) fn delete_session_impl(
    state: &AppState,
    store: &SessionStore,
    session_id: Uuid,
    confirm: bool,
) -> Result<DeleteOutcome, CommandError> {
    delete_session_with(
        state,
        store,
        session_id,
        confirm,
        import_io::remove_session_files,
    )
}

pub(super) fn delete_session_with(
    state: &AppState,
    store: &SessionStore,
    session_id: Uuid,
    confirm: bool,
    remove_session_files: impl FnOnce(&Path, &str, &str) -> bool,
) -> Result<DeleteOutcome, CommandError> {
    if !confirm {
        return Err(CommandError {
            code: "CONFIRMATION_REQUIRED".to_string(),
            message: "deleting a session also deletes its imported images; pass confirm=true after asking the user".to_string(),
        });
    }
    let (project_id, images) = {
        // Held across the three steps so an import or move cannot slip between.
        let _guard = state.db.lock().map_err(lock_err)?;
        let session = store.get_session(session_id)?;
        let images = store.get_images_by_session(session_id)?;
        store.delete_session(session_id)?;
        (session.project_id, images)
    };
    let cache_dir = state.library_root.join(".thumbs");
    let cache_keys: Vec<_> = images
        .iter()
        .filter_map(|image| thumbnail::thumbnail_cache_key(Path::new(&image.file_path)).ok())
        .collect();
    let project = project_id.to_string();
    let session = session_id.to_string();
    let removed = remove_session_files(&state.library_root, &project, &session)
        || import_io::trash_session_folder(&state.library_root, &project, &session);
    for key in cache_keys {
        thumbnail::discard_by_key(&key, &cache_dir);
    }
    if removed {
        return Ok(DeleteOutcome { files_left: false });
    }
    eprintln!(
        "warning: some copies of a deleted session stay on disk outside \
         .trash; remove them manually or retry"
    );
    Ok(DeleteOutcome { files_left: true })
}

/// The result of deleting one image.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteImageOutcome {
    /// `true` when the copy could not be removed or rescued into `.trash/`
    /// and remains on disk under the session's folder.
    pub files_left: bool,
}

/// Deletes one image: its row, its pair link, and its copied file.
///
/// Destructive, so `confirm` must be `true`; the UI asks the user first and
/// the command refuses without it (`CONFIRMATION_REQUIRED`). The row goes
/// first (in one transaction, unlinking a JPEG/DNG partner and demoting a
/// surviving lone DNG); the file is then removed, or rescued into `.trash/`
/// when a direct removal fails.
///
/// A file outside the app-owned project layout — a migrated row pointing at
/// the user's original — is deliberately left untouched: rows are the app's,
/// originals are the user's.
#[tauri::command]
pub async fn delete_image(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    image_id: Uuid,
    confirm: bool,
) -> Result<DeleteImageOutcome, CommandError> {
    let app = state.inner().clone();
    let task_app = handle.clone();
    let (outcome, session_id) = tauri::async_runtime::spawn_blocking(move || {
        let store = task_app.state::<SessionStore>();
        delete_image_impl(&app, &store, image_id, confirm)
    })
    .await
    .map_err(join_err)??;
    spawn_blur_tasks(&handle, vec![session_id]);
    Ok(outcome)
}

/// Testable core of [`delete_image`]: identical behaviour against an owned
/// [`AppState`], without Tauri plumbing.
pub(crate) fn delete_image_impl(
    state: &AppState,
    store: &SessionStore,
    image_id: Uuid,
    confirm: bool,
) -> Result<(DeleteImageOutcome, Uuid), CommandError> {
    if !confirm {
        return Err(CommandError {
            code: "CONFIRMATION_REQUIRED".to_string(),
            message: "deleting an image also moves its library copy to the trash; \
                 pass confirm=true after asking the user"
                .to_string(),
        });
    }
    let (file_path, session_id) = {
        let _guard = state.db.lock().map_err(lock_err)?;
        let image = store.get_image(image_id)?;
        store.delete_image_row(image_id)?;
        store.finalize_after_change(image.session_id);
        (image.file_path, image.session_id)
    };
    // Only files inside the app-owned project layout are removed.
    let path = Path::new(&file_path);
    let cache_dir = state.library_root.join(".thumbs");
    let cache_key = thumbnail::thumbnail_cache_key(path).ok();
    let files_left = if import_io::is_library_copy(&state.library_root, path) {
        match import_io::discard_image_file(&state.library_root, path) {
            Ok(()) => false,
            Err(err) => {
                eprintln!(
                    "warning: could not remove or rescue image copy ({:?})",
                    err.kind()
                );
                true
            }
        }
    } else {
        false
    };
    if let Some(key) = cache_key {
        thumbnail::discard_by_key(&key, &cache_dir);
    }
    Ok((DeleteImageOutcome { files_left }, session_id))
}

/// Moves one image into another session of the same project.
///
/// Both the row and the file move: the file is renamed into the target
/// session's `images/` folder first, then the row is updated to the new path
/// in one transaction. If the row update fails the file is moved back, so
/// the row and the disk cannot disagree. The moved image loses its pair
/// link; a DNG partner left behind is demoted, and the moved DNG itself is
/// demoted too when it was one.
///
/// # Errors
///
/// `IMAGE_NOT_FOUND`/`SESSION_NOT_FOUND` for unknown ids, `SAME_SESSION` when
/// the target is the image's own session, `CROSS_PROJECT_IMAGE` for another
/// project (an image only ever belongs to one project), `NOT_A_LIBRARY_COPY`
/// when the row still points outside the app library, and `STORAGE_ERROR`
/// when the file cannot be moved.
#[tauri::command]
pub async fn move_image_to_session(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    image_id: Uuid,
    target_session_id: Uuid,
) -> Result<(), CommandError> {
    let app = state.inner().clone();
    let task_app = handle.clone();
    let source_session_id = tauri::async_runtime::spawn_blocking(move || {
        let store = task_app.state::<SessionStore>();
        move_image_impl(&app, &store, image_id, target_session_id)
    })
    .await
    .map_err(join_err)??;
    spawn_blur_tasks(&handle, vec![source_session_id, target_session_id]);
    Ok(())
}

/// Testable core of [`move_image_to_session`].
pub(crate) fn move_image_impl(
    state: &AppState,
    store: &SessionStore,
    image_id: Uuid,
    target_session_id: Uuid,
) -> Result<Uuid, CommandError> {
    move_image_with(
        state,
        store,
        image_id,
        target_session_id,
        import_io::relocate_image_file,
    )
}

pub(super) fn move_image_with(
    state: &AppState,
    store: &SessionStore,
    image_id: Uuid,
    target_session_id: Uuid,
    relocate_image_file: impl FnOnce(&Path, &Path) -> Result<std::path::PathBuf, SessionError>,
) -> Result<Uuid, CommandError> {
    let _guard = state.db.lock().map_err(lock_err)?;
    let (image, source, target) = validate_image_and_target(store, image_id, target_session_id)?;
    // Moving touches the user's disk: only the app's own copies may leave
    // their folder. A migrated row may still point at the user's original,
    // which must never be moved out from under them.
    if !import_io::is_library_copy(&state.library_root, Path::new(&image.file_path)) {
        return Err(CommandError {
            code: "NOT_A_LIBRARY_COPY".to_string(),
            message: "this row points outside the app library, so its file is left where it \
                 is; only images the app copied can move between sessions"
                .to_string(),
        });
    }
    let dest_dir = import_io::session_images_dir(
        &state.library_root,
        &target.project_id.to_string(),
        &target_session_id.to_string(),
    );
    let cache_dir = state.library_root.join(".thumbs");
    // Compute the old thumbnail key before the file is relocated, since key
    // computation needs the file's metadata on disk.
    let old_thumb_key = thumbnail::thumbnail_cache_key(Path::new(&image.file_path)).ok();
    let new_path = relocate_image_file(Path::new(&image.file_path), &dest_dir)?;
    // Store the resolved form so later library checks never trip over a
    // symlinked library root. `dunce` matches what import stores: it leaves
    // the `\\?\` prefix off on Windows, so every stored path has one shape.
    let new_path = dunce::canonicalize(&new_path).unwrap_or(new_path);
    let new_path_string = new_path.display().to_string();
    if let Err(err) = store.move_image_row(image_id, target_session_id, &new_path_string) {
        // Roll the file back to the exact original path so the row and the
        // disk cannot disagree.
        if let Err(rollback_err) = std::fs::rename(&new_path, &image.file_path) {
            eprintln!(
                "warning: a failed move could not be rolled back on disk; \
                 the row and its file disagree until the next move succeeds"
            );
            return Err(CommandError {
                code: "STORAGE_ERROR".to_string(),
                message: format!("{err}; rollback also failed: {rollback_err}"),
            });
        }
        return Err(err.into());
    }
    if let Some(key) = old_thumb_key {
        thumbnail::discard_by_key(&key, &cache_dir);
    }
    store.finalize_after_change(source.id);
    store.finalize_after_change(target_session_id);
    Ok(source.id)
}

/// Copies one image into another session of the same project.
///
/// The file is copied (byte-for-byte, suffix-named so nothing is replaced)
/// into the target session's `images/` folder, then a new row is inserted
/// with a fresh id. The copy is a lone image: no pair link, and only a JPEG
/// starts analysis-ready. This is an explicit copy of content already in the
/// project, so the import duplicate rules do not apply.
///
/// # Errors
///
/// Same as [`move_image_to_session`], with `STORAGE_ERROR` when the file
/// cannot be copied.
#[tauri::command]
pub async fn copy_image_to_session(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    image_id: Uuid,
    target_session_id: Uuid,
) -> Result<(), CommandError> {
    let app = state.inner().clone();
    let task_app = handle.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let store = task_app.state::<SessionStore>();
        copy_image_impl(&app, &store, image_id, target_session_id)
    })
    .await
    .map_err(join_err)?;
    if result.is_ok() {
        spawn_blur_tasks(&handle, vec![target_session_id]);
    }
    result
}

/// Testable core of [`copy_image_to_session`].
pub(crate) fn copy_image_impl(
    state: &AppState,
    store: &SessionStore,
    image_id: Uuid,
    target_session_id: Uuid,
) -> Result<(), CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    let (image, _source, target) = validate_image_and_target(store, image_id, target_session_id)?;
    if !import_io::is_library_copy(&state.library_root, Path::new(&image.file_path)) {
        return Err(CommandError {
            code: "NOT_A_LIBRARY_COPY".to_string(),
            message: "this row points outside the app library; only images the app copied \
                 can be copied between sessions"
                .to_string(),
        });
    }
    let dest_dir = import_io::session_images_dir(
        &state.library_root,
        &target.project_id.to_string(),
        &target_session_id.to_string(),
    );
    // A copy of an image that is still waiting for its blur score has no
    // score either, so it must wait in the queue too.
    let source_queued = crate::modules::module_01::blur_queue::is_queued(&conn, image.id)?;
    let new_path = import_io::copy_image_file(Path::new(&image.file_path), &dest_dir)?;
    // Store the resolved form so later library checks never trip over a
    // symlinked library root. `dunce` matches what import stores: it leaves
    // the `\\?\` prefix off on Windows, so every stored path has one shape.
    let stored_path = dunce::canonicalize(&new_path).unwrap_or_else(|_| new_path.clone());
    let copy = Image {
        id: Uuid::new_v4(),
        session_id: target_session_id,
        file_path: stored_path.display().to_string(),
        raw_sibling_id: None,
        analysis_ready: Some(image.format.as_deref() == Some("jpeg")),
        ..image
    };
    if let Err(err) = store.insert_copied_image(&copy, source_queued) {
        // The row is the source of truth; a copy that never got one is
        // removed again. If even that fails, say so — the file is an orphan
        // the background sweep will collect.
        if std::fs::remove_file(&new_path).is_err() {
            eprintln!(
                "warning: a copy whose row failed to insert stays on disk; \
                 the background sweep will collect it"
            );
        }
        return Err(err.into());
    }
    store.finalize_after_change(target_session_id);
    Ok(())
}

/// Reads the image and both sessions while the caller holds the database lock,
/// enforcing the rules that need no disk: same project, different session.
fn validate_image_and_target(
    store: &SessionStore,
    image_id: Uuid,
    target_session_id: Uuid,
) -> Result<(Image, Session, Session), CommandError> {
    let image = store.get_image(image_id)?;
    let source = store.get_session(image.session_id)?;
    let target = store.get_session(target_session_id)?;
    if source.project_id != target.project_id {
        return Err(CommandError {
            code: "CROSS_PROJECT_IMAGE".to_string(),
            message: "images can only move or copy between sessions of the same project"
                .to_string(),
        });
    }
    if source.id == target_session_id {
        return Err(CommandError {
            code: "SAME_SESSION".to_string(),
            message: "the image is already in that session".to_string(),
        });
    }
    Ok((image, source, target))
}
