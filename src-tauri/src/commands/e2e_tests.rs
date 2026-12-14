//! End-to-end tests for the whole command surface of Module 1.
//!
//! There is a test-side seam around the Tauri runtime. The `*_impl` functions
//! behind the `#[tauri::command]` wrappers run against a plain [`AppState`] —
//! the same database, library root, and session folder movement the real
//! process has — so these tests can answer "does deleting a session actually
//! leave no dangling copies?" without patching the frontend or launching an
//! app instance.
//!
//! Deliberately not unit-level: each test drives the full command path with a
//! real SQLite file, then verifies data-level truth (rows gone, files gone,
//! copies in `.trash`) rather than looking at one function in isolation.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::TempDir;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::flight_session;
use crate::modules::module_01::import_io::session_images_dir;
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::executor::ActiveJobTracker;
use crate::AppState;

use super::import::{get_analysis_input_impl, import_images_impl};
use super::session::{
    copy_image_impl, delete_image_impl, delete_session_impl, get_image_metadata_impl,
    get_images_by_session_impl, move_image_impl, move_image_with, DeleteOutcome,
};

/// Resolves a path when the OS will, so assertions survive a library root that
/// is only a symlink (macOS temp folders).
fn resolved(path: &std::path::Path) -> std::path::PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Full app state over real tempdirs: on-disk SQLite, real library root.
struct TestEnv {
    state: AppState,
    store: SessionStore,
    result_store: crate::plugin_manager::result_store::ResultStore,
    /// Owns the database file and the library root (dropped last).
    #[allow(dead_code)]
    _root: TempDir,
    /// Where synthetic JPEG/DNG sources are written per test.
    source_dir: TempDir,
}

/// Fresh app state with the current schema, over real dirs and a real file.
fn test_env() -> TestEnv {
    test_env_with_db(flight_session::init_schema)
}

/// Each e2e test starts from a real file, not an in-memory connection: the
/// command path opens schema-bearing databases in production too.
fn test_env_with_db<F>(init: F) -> TestEnv
where
    F: FnOnce(&rusqlite::Connection) -> Result<(), SessionError>,
{
    let root = tempfile::tempdir().expect("test root");
    let db_path = root.path().join("aerial.db");
    let conn = rusqlite::Connection::open(&db_path).expect("scratch db");
    init(&conn).expect("scratch schema");
    let state = AppState {
        plugins: Arc::new(RwLock::new(
            crate::plugin_manager::registry::PluginRegistry::new(),
        )),
        jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
        state_path: None,
        db: Arc::new(Mutex::new(conn)),
        library_root: Arc::new(root.path().join("library")),
    };
    let source_dir = tempfile::tempdir().expect("source dir");
    TestEnv {
        state,
        store: SessionStore::new(db_path.clone()),
        result_store: crate::plugin_manager::result_store::ResultStore::new(db_path),
        _root: root,
        source_dir,
    }
}

fn env_session(env: &TestEnv) -> Uuid {
    let project = env
        .store
        .create_project("Test Project".into(), None)
        .expect("project");
    env.store
        .create_session(project.id, Some("e2e".into()))
        .expect("session")
        .id
}

/// A synthetic-but-real JPEG the import pipeline can read back.
fn write_jpeg(dir: &std::path::Path, name: &str, seed: u8) -> std::path::PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([seed.wrapping_add((x * 3) as u8), (y * 5) as u8, 64])
    });
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

/// A synthetic DNG the metadata reader accepts: a bare TIFF IFD.
fn write_dng(dir: &std::path::Path, name: &str, width: u32, height: u32) -> std::path::PathBuf {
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
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write synthetic dng");
    path
}

fn sources(paths: &[std::path::PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect()
}

/// All files below `dir`, sorted.
fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return files,
            Err(err) => panic!("read {}: {err}", current.display()),
        } {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn e2e_import_folder_copies_records_and_emits_progress() {
    let env = test_env();
    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    write_jpeg(env.source_dir.path(), "DJI_0002.JPG", 2);
    let sources = sources(&[env.source_dir.path().to_path_buf()]);

    let mut events: Vec<(usize, usize, String)> = Vec::new();
    let report = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |done, total, path| {
            events.push((done, total, path.to_string()));
        },
    )
    .expect("folder import");

    assert_eq!(report.imported_image_ids.len(), 2);
    assert!(report.duplicates.is_empty());
    assert!(report.rejected.is_empty());
    assert!(report.not_analysis_ready.is_empty());

    // Copy-on-import: the library holds the bytes after the source dies.
    let conn = env.state.db.lock().expect("db lock");
    let mut images = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    drop(conn);
    images.sort_by(|a, b| a.file_path.cmp(&b.file_path));
    assert_eq!(images.len(), 2);
    let mut stored_files: Vec<String> = images.iter().map(|i| i.file_path.clone()).collect();
    stored_files.sort();
    for event in &events {
        let (done, total, path) = event;
        assert_eq!(*total, 2, "total stable across events");
        let _ = (done, total, path);
    }
    let mut event_paths: Vec<String> = events.iter().map(|e| e.2.clone()).collect();
    event_paths.sort();
    assert_eq!(event_paths, stored_files);
    // done climbs to total exactly once per file, on the last event.
    assert_eq!(events[1].0, events[1].1);
}

#[test]
fn e2e_reimport_reports_duplicates_and_copies_nothing() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    let _ = jpeg;
    let sources = sources(&[env.source_dir.path().to_path_buf()]);

    let first = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("first import");
    assert_eq!(first.imported_image_ids.len(), 1);

    let second = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("second import");
    assert!(second.imported_image_ids.is_empty(), "nothing re-copied");
    assert_eq!(second.duplicates.len(), 1, "reported as duplicate");
    assert!(second.rejected.is_empty());

    // The library still holds exactly one copy for the session.
    let project_id = env_session_project(&env, session_id);
    let session_dir = session_images_dir(
        &env.state.library_root,
        &project_id,
        &session_id.to_string(),
    );
    assert_eq!(
        files_under(&session_dir).len(),
        1,
        "no additional copy was written"
    );
}

#[test]
fn e2e_same_batch_duplicates_resolve_to_the_retained_image_in_that_project() {
    let env = test_env();
    let session_id = env_session(&env);
    let project_id = env.store.get_session(session_id).unwrap().project_id;
    let other_session_id = env_other_project_session(&env);
    let other_project_id = env.store.get_session(other_session_id).unwrap().project_id;
    let directory = env.source_dir.path();
    let original = write_jpeg(directory, "original.jpg", 1);
    let renamed = directory.join("renamed.jpg");
    std::fs::copy(&original, &renamed).unwrap();
    let same_bytes = sources(&[original, renamed]);

    let report = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &same_bytes,
        false,
        |_, _, _| {},
    )
    .expect("same batch import");
    assert_eq!(report.imported_image_ids.len(), 1);
    assert!(report.rejected.is_empty());
    assert_eq!(report.duplicates.len(), 1);
    let skipped = &report.duplicates[0];
    assert_eq!(skipped.existing_image_id, report.imported_image_ids[0]);
    let retained_id = Uuid::parse_str(&skipped.existing_image_id).unwrap();
    let matches = env
        .store
        .get_duplicate_matches(project_id, vec![retained_id])
        .unwrap();
    assert_eq!(matches.len(), 1);
    let matched = &matches[0];
    assert_eq!(matched.image_id, skipped.existing_image_id);
    assert_eq!(matched.session_id, session_id.to_string());
    assert_eq!(matched.session_name, "e2e");
    assert_ne!(
        std::path::Path::new(&skipped.source_path)
            .file_name()
            .unwrap(),
        matched.file_name.as_str()
    );

    let other = import_images_impl(
        &env.state,
        &env.store,
        other_session_id,
        &same_bytes[..1],
        false,
        |_, _, _| {},
    )
    .expect("other project import");
    assert_eq!(other.imported_image_ids.len(), 1);
    assert!(other.duplicates.is_empty());
    assert!(env
        .store
        .get_duplicate_matches(other_project_id, vec![retained_id])
        .unwrap()
        .is_empty());
}

fn env_session_project(env: &TestEnv, session_id: Uuid) -> String {
    let conn = env.state.db.lock().expect("db lock");
    flight_session::get_session(&conn, session_id)
        .expect("session")
        .project_id
        .to_string()
}

#[test]
fn e2e_get_analysis_input_uses_jpeg_for_paired_dng() {
    let env = test_env();
    let session_id = env_session(&env);
    let _jpeg = write_jpeg(env.source_dir.path(), "DJI_0003.JPG", 3);
    let _dng = write_dng(env.source_dir.path(), "DJI_0003.DNG", 5, 4);
    let sources = sources(&[env.source_dir.path().to_path_buf()]);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("pair import");

    let conn = env.state.db.lock().expect("db lock");
    let images = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    drop(conn);
    let dng_row = images
        .iter()
        .find(|row| row.file_path.ends_with("DJI_0003.DNG"))
        .expect("dng row");
    let jpeg_row = images
        .iter()
        .find(|row| row.file_path.ends_with("DJI_0003.JPG"))
        .expect("jpeg row");
    // The pair link is what makes the DNG analysable at all.
    assert_eq!(
        dng_row.raw_sibling_id.map(|id| id == jpeg_row.id),
        Some(true),
        "dng points at its jpeg pair"
    );

    let metadata = get_analysis_input_impl(&env.state, &env.store, dng_row.id)
        .expect("analysis input for the paired dng");
    assert_eq!(
        std::path::Path::new(&metadata.path),
        std::path::Path::new(&jpeg_row.file_path),
        "the analysis input is the jpeg copy, not the dng"
    );
    assert_eq!(metadata.width, 8);
}

#[test]
fn e2e_delete_session_requires_confirm_then_removes_rows_and_files() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    let _ = jpeg;
    let sources = sources(&[env.source_dir.path().to_path_buf()]);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("import");

    // Without `confirm` the command must not move anything.
    let refusal = delete_session_impl(&env.state, &env.store, session_id, false)
        .expect_err("deletion without confirmation is refused");
    assert_eq!(refusal.code, "CONFIRMATION_REQUIRED");
    {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_session(&conn, session_id)
            .expect("session still present before confirmation");
    }
    assert!(
        !files_under(&env.state.library_root.join("projects")).is_empty(),
        "copies untouched before confirmation"
    );

    let outcome = delete_session_impl(&env.state, &env.store, session_id, true).expect("delete");
    assert!(!outcome.files_left, "nothing left behind");
    {
        let conn = env.state.db.lock().expect("db lock");
        let err = flight_session::get_session(&conn, session_id)
            .expect_err("session deleted from database");
        assert!(matches!(err, SessionError::NotFound { .. }), "{err:?}",);
        assert!(
            flight_session::get_images_by_session(&conn, session_id)
                .expect("query after delete")
                .is_empty(),
            "image rows deleted too"
        );
    }
    // Copies live under `projects/`; `.thumbs` thumbnails are derived cache,
    // not copies, and are deliberately not part of this assertion.
    assert!(
        files_under(&env.state.library_root.join("projects")).is_empty(),
        "library has no stray copies after deletion"
    );
    assert!(
        files_under(&env.state.library_root.join(".trash")).is_empty(),
        "nothing needed rescuing in this happy path"
    );
}

#[test]
fn e2e_sweep_trashes_orphan_in_known_session_only() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    let _ = jpeg;
    let sources = sources(&[env.source_dir.path().to_path_buf()]);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("import");

    // A session the sweep does not know must never be touched.
    let unknown_dir = env
        .state
        .library_root
        .join("projects")
        .join(Uuid::new_v4().to_string())
        .join("sessions")
        .join(Uuid::new_v4().to_string())
        .join("images");
    std::fs::create_dir_all(&unknown_dir).expect("create unknown scope");
    let other_library_file = unknown_dir.join("stray_from_other_library.JPG");
    std::fs::write(&other_library_file, b"not ours").expect("stray");

    // First run: nothing unreferenced within known scopes yet.
    let trashed = crate::run_library_sweep(
        &env.state.db,
        &env.store,
        &env.state.library_root,
        Duration::ZERO,
    );
    assert_eq!(trashed, 0, "nothing unreferenced in known scopes");

    // Now stage a real orphan in the known session and re-run.
    let project_id = env_session_project(&env, session_id);
    let known_images = session_images_dir(
        &env.state.library_root,
        &project_id,
        &session_id.to_string(),
    );
    let orphan = known_images.join("orphan.JPG");
    std::fs::write(&orphan, b"orphaned").expect("orphan file");
    let trashed = crate::run_library_sweep(
        &env.state.db,
        &env.store,
        &env.state.library_root,
        Duration::ZERO,
    );
    assert_eq!(trashed, 1, "the real orphan moved to .trash");

    let referenced = {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_images_by_session(&conn, session_id).expect("rows")[0]
            .file_path
            .clone()
    };
    assert!(
        std::path::Path::new(&referenced).is_file(),
        "the referenced copy survives the sweep"
    );
    assert!(
        other_library_file.is_file(),
        "an unknown session's files are never swept"
    );
    let trashed_files = files_under(&env.state.library_root.join(".trash"));
    assert_eq!(trashed_files.len(), 1);
    assert!(
        trashed_files[0]
            .to_string_lossy()
            .ends_with("images/orphan.JPG"),
        "trash keeps the session-relative layout: {trashed_files:?}"
    );
    assert_eq!(
        std::fs::read(&trashed_files[0]).expect("orphan"),
        b"orphaned"
    );
}

#[cfg(unix)]
#[test]
fn e2e_delete_session_does_not_follow_symlinked_images_directory() {
    use std::os::unix::fs::symlink;

    let env = test_env();
    let session_id = env_session(&env);
    let project_id = env_session_project(&env, session_id);
    let images = session_images_dir(
        &env.state.library_root,
        &project_id,
        &session_id.to_string(),
    );
    std::fs::create_dir_all(images.parent().expect("session parent")).expect("create session");
    let outside = env._root.path().join("outside");
    std::fs::create_dir(&outside).expect("outside dir");
    let sentinel = outside.join("keep.txt");
    std::fs::write(&sentinel, b"outside library").expect("sentinel");
    symlink(&outside, &images).expect("symlink images outside library");

    let outcome =
        delete_session_impl(&env.state, &env.store, session_id, true).expect("delete session rows");
    assert!(
        outcome.files_left,
        "unsafe external link is reported as remaining"
    );
    assert_eq!(
        std::fs::read(&sentinel).expect("outside data survives"),
        b"outside library"
    );
    assert!(std::fs::symlink_metadata(&images)
        .expect("link remains")
        .file_type()
        .is_symlink());
}

#[cfg(unix)]
#[test]
fn e2e_sweep_skips_symlinked_known_scope_directories() {
    use std::os::unix::fs::symlink;

    let env = test_env();
    let session_id = env_session(&env);
    let project_id = env_session_project(&env, session_id);
    let session_dir = env
        .state
        .library_root
        .join("projects")
        .join(project_id)
        .join("sessions")
        .join(session_id.to_string());
    std::fs::create_dir_all(session_dir.parent().expect("sessions parent")).expect("parent");
    let outside = env._root.path().join("outside");
    std::fs::create_dir(&outside).expect("outside dir");
    let sentinel = outside.join("keep.txt");
    std::fs::write(&sentinel, b"outside library").expect("sentinel");
    symlink(&outside, &session_dir).expect("symlink session outside library");

    let moved = crate::run_library_sweep(
        &env.state.db,
        &env.store,
        &env.state.library_root,
        Duration::ZERO,
    );
    assert_eq!(moved, 0);
    assert_eq!(
        std::fs::read(&sentinel).expect("outside data survives"),
        b"outside library"
    );
}

#[cfg(unix)]
struct RestoreMode {
    path: std::path::PathBuf,
    mode: u32,
}

#[cfg(unix)]
impl RestoreMode {
    fn readonly(path: &std::path::Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path).expect("mode metadata");
        let mode = metadata.permissions().mode();
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o500);
        std::fs::set_permissions(path, permissions).expect("make directory read only");
        Self {
            path: path.to_path_buf(),
            mode,
        }
    }

    fn restore(&self) {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(&self.path) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(self.mode);
            let _ = std::fs::set_permissions(&self.path, permissions);
        }
    }
}

#[cfg(unix)]
impl Drop for RestoreMode {
    fn drop(&mut self) {
        self.restore();
    }
}

#[test]
fn e2e_delete_session_rescues_images_when_direct_removal_fails() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "rescue.JPG", 10);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, session_id);
    let original_bytes = std::fs::read(&image.file_path).expect("image bytes");
    let outcome =
        super::session::delete_session_with(&env.state, &env.store, session_id, true, |_, _, _| {
            false
        })
        .expect("delete and rescue");
    assert!(
        !outcome.files_left,
        "whole images folder should move to trash"
    );
    let trashed = files_under(&env.state.library_root.join(".trash"));
    assert_eq!(trashed.len(), 1);
    assert_eq!(
        std::fs::read(&trashed[0]).expect("rescued bytes"),
        original_bytes
    );
}

#[cfg(unix)]
#[test]
fn e2e_delete_session_reports_partial_rescue_when_trash_is_read_only() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "partial.JPG", 11);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, session_id);
    let images = std::path::Path::new(&image.file_path)
        .parent()
        .expect("images dir");
    let trash = env.state.library_root.join(".trash");
    std::fs::create_dir_all(&trash).expect("trash directory");
    let images_guard = RestoreMode::readonly(images);
    let trash_guard = RestoreMode::readonly(&trash);
    let probe = images.join("permission-probe");
    if std::fs::write(&probe, b"probe").is_ok() {
        trash_guard.restore();
        images_guard.restore();
        let _ = std::fs::remove_file(probe);
        return;
    }

    let outcome =
        delete_session_impl(&env.state, &env.store, session_id, true).expect("delete rows");
    assert!(outcome.files_left, "failed rescue must be surfaced");
    assert!(
        std::path::Path::new(&image.file_path).is_file(),
        "uncopied file stays in place"
    );
    assert!(
        files_under(&trash).is_empty(),
        "failed rescue publishes no partial trash file"
    );
}

#[test]
fn e2e_get_analysis_input_rejects_unknown_image() {
    let env = test_env();
    let error = get_analysis_input_impl(&env.state, &env.store, Uuid::new_v4())
        .expect_err("unknown id is rejected");
    assert_eq!(error.code, "IMAGE_NOT_FOUND");
}

#[test]
fn e2e_import_rejects_unknown_session() {
    let env = test_env();
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    let error = import_images_impl(
        &env.state,
        &env.store,
        Uuid::new_v4(),
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect_err("unknown session is rejected");
    assert_eq!(error.code, "SESSION_NOT_FOUND");
}

#[test]
fn e2e_import_rejects_truncated_jpeg_and_copies_nothing() {
    let env = test_env();
    let session_id = env_session(&env);
    let good = write_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    let bytes = std::fs::read(&good).expect("read jpeg");
    let cut = env.source_dir.path().join("DJI_0002.JPG");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).expect("write truncated jpeg");

    let report = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[good, cut.clone()]),
        false,
        |_, _, _| {},
    )
    .expect("import runs");

    assert_eq!(report.imported_image_ids.len(), 1);
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(report.rejected[0].source_path, cut.display().to_string());
    assert_eq!(report.rejected[0].reason.code(), "DAMAGED_IMAGE");
    let copies = files_under(&env.state.library_root.join("projects"));
    assert_eq!(
        copies.len(),
        1,
        "only the complete JPEG is copied: {copies:?}"
    );
}

#[test]
fn e2e_delete_outcome_serializes_camel_case() {
    let outcome = DeleteOutcome { files_left: true };
    let json = serde_json::to_string(&outcome).expect("serialize");
    assert_eq!(json, r#"{"filesLeft":true}"#);
}

/// A second session in the same project as `session_id`.
fn env_sibling_session(env: &TestEnv, session_id: Uuid) -> Uuid {
    let project_id = env
        .store
        .get_session(session_id)
        .expect("session")
        .project_id;
    env.store
        .create_session(project_id, Some("tujuan".into()))
        .expect("sibling session")
        .id
}

/// A session in a brand-new project.
fn env_other_project_session(env: &TestEnv) -> Uuid {
    let project = env
        .store
        .create_project("Other Project".into(), None)
        .expect("project");
    env.store
        .create_session(project.id, Some("lain".into()))
        .expect("session")
        .id
}

/// The only image row of a session.
fn only_image(env: &TestEnv, session_id: Uuid) -> crate::models::Image {
    let conn = env.state.db.lock().expect("db lock");
    let mut rows = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    assert_eq!(rows.len(), 1, "one image expected");
    rows.remove(0)
}

#[test]
fn e2e_delete_image_requires_confirm_then_removes_row_and_copy() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0010.JPG", 10);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, session_id);
    let project = env_session_project(&env, session_id);
    let session_dir =
        session_images_dir(&env.state.library_root, &project, &session_id.to_string());

    let refusal = delete_image_impl(&env.state, &env.store, image.id, false)
        .expect_err("confirm is required");
    assert_eq!(refusal.code, "CONFIRMATION_REQUIRED");
    {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_image(&conn, image.id).expect("row untouched before confirmation");
    }
    assert_eq!(files_under(&session_dir).len(), 1, "copy untouched too");

    let (outcome, _) = delete_image_impl(&env.state, &env.store, image.id, true).expect("delete");
    assert!(!outcome.files_left, "nothing left behind");
    {
        let conn = env.state.db.lock().expect("db lock");
        assert!(matches!(
            flight_session::get_image(&conn, image.id),
            Err(SessionError::ImageNotFound { .. })
        ));
        assert!(flight_session::get_images_by_session(&conn, session_id)
            .expect("rows")
            .is_empty());
    }
    assert!(
        files_under(&session_dir).is_empty(),
        "copy removed from disk"
    );
}

#[test]
fn e2e_delete_image_demotes_the_dng_left_behind() {
    let env = test_env();
    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "DJI_0011.JPG", 11);
    write_dng(env.source_dir.path(), "DJI_0011.DNG", 8, 6);
    let sources = sources(&[env.source_dir.path().to_path_buf()]);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources,
        true,
        |_, _, _| {},
    )
    .expect("pair import");

    let (jpeg, dng_id) = {
        let conn = env.state.db.lock().expect("db lock");
        let rows = flight_session::get_images_by_session(&conn, session_id).expect("rows");
        let jpeg = rows
            .iter()
            .find(|row| row.file_path.ends_with(".JPG"))
            .expect("jpeg row")
            .clone();
        let dng_id = rows
            .iter()
            .find(|row| row.file_path.ends_with(".DNG"))
            .expect("dng row")
            .id;
        (jpeg, dng_id)
    };

    delete_image_impl(&env.state, &env.store, jpeg.id, true).expect("delete jpeg");

    let conn = env.state.db.lock().expect("db lock");
    let dng = flight_session::get_image(&conn, dng_id).expect("dng survives");
    assert_eq!(dng.raw_sibling_id, None, "the pair link is cleared");
    assert_eq!(
        dng.analysis_ready,
        Some(false),
        "a lone dng is not analysable"
    );
}

#[test]
fn e2e_move_image_between_sessions_relocates_row_and_file() {
    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0012.JPG", 12);
    import_images_impl(
        &env.state,
        &env.store,
        source_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, source_id);
    let project = env_session_project(&env, source_id);
    let source_dir = session_images_dir(&env.state.library_root, &project, &source_id.to_string());
    let target_dir = session_images_dir(&env.state.library_root, &project, &target_id.to_string());

    move_image_impl(&env.state, &env.store, image.id, target_id).expect("move");

    {
        let conn = env.state.db.lock().expect("db lock");
        let moved = flight_session::get_image(&conn, image.id).expect("row survives the move");
        assert_eq!(moved.session_id, target_id);
        assert!(
            resolved(std::path::Path::new(&moved.file_path)).starts_with(resolved(&target_dir)),
            "row points at the target folder: {}",
            moved.file_path
        );
        assert!(
            flight_session::get_images_by_session(&conn, source_id)
                .expect("rows")
                .is_empty(),
            "the image left the source session"
        );
    }
    assert!(files_under(&source_dir).is_empty(), "no file left behind");
    assert_eq!(files_under(&target_dir).len(), 1, "the file moved");
}

#[test]
fn e2e_copy_image_between_sessions_duplicates_row_and_file() {
    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0013.JPG", 13);
    import_images_impl(
        &env.state,
        &env.store,
        source_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, source_id);
    let project = env_session_project(&env, source_id);
    let source_dir = session_images_dir(&env.state.library_root, &project, &source_id.to_string());
    let target_dir = session_images_dir(&env.state.library_root, &project, &target_id.to_string());

    copy_image_impl(&env.state, &env.store, image.id, target_id).expect("copy");

    {
        let conn = env.state.db.lock().expect("db lock");
        let original = flight_session::get_image(&conn, image.id).expect("original survives");
        assert_eq!(original.session_id, source_id);
        let copied = flight_session::get_images_by_session(&conn, target_id).expect("rows");
        assert_eq!(copied.len(), 1, "one copied row in the target session");
        let copy = &copied[0];
        assert_ne!(copy.id, original.id, "the copy is its own image");
        assert_eq!(copy.raw_sibling_id, None, "a copy starts unpaired");
        assert_eq!(copy.analysis_ready, Some(true), "a lone jpeg is analysable");
        let expected = original
            .file_path
            .replace(&source_id.to_string(), &target_id.to_string());
        assert_eq!(
            resolved(std::path::Path::new(&copy.file_path)),
            resolved(std::path::Path::new(&expected)),
            "the copy lands beside the original, symlink prefix or not"
        );
    }
    assert_eq!(files_under(&source_dir).len(), 1, "the original copy stays");
    assert_eq!(
        files_under(&target_dir).len(),
        1,
        "the duplicated file landed"
    );
}

#[test]
fn e2e_image_actions_refuse_other_projects() {
    let env = test_env();
    let source_id = env_session(&env);
    let other_id = env_other_project_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0014.JPG", 14);
    import_images_impl(
        &env.state,
        &env.store,
        source_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, source_id);

    let moved = move_image_impl(&env.state, &env.store, image.id, other_id)
        .expect_err("cross-project move");
    assert_eq!(moved.code, "CROSS_PROJECT_IMAGE");
    let copied = copy_image_impl(&env.state, &env.store, image.id, other_id)
        .expect_err("cross-project copy");
    assert_eq!(copied.code, "CROSS_PROJECT_IMAGE");
    let same =
        move_image_impl(&env.state, &env.store, image.id, source_id).expect_err("same session");
    assert_eq!(same.code, "SAME_SESSION");
}

/// The macOS shape: `library_root` reaches the files through a symlink while
/// the import stores the resolved path, so a text `starts_with` check can
/// miss the app's own copy and leave it on disk after a delete.
#[cfg(unix)]
#[test]
fn e2e_delete_image_works_when_the_library_root_is_a_symlink() {
    let root = tempfile::tempdir().expect("test root");
    let db_path = root.path().join("aerial.db");
    let conn = rusqlite::Connection::open(&db_path).expect("scratch db");
    flight_session::init_schema(&conn).expect("scratch schema");
    let real_library = root.path().join("library-real");
    std::fs::create_dir_all(&real_library).expect("real library");
    let link_library = root.path().join("library");
    std::os::unix::fs::symlink(&real_library, &link_library).expect("symlink library");
    let env = TestEnv {
        state: AppState {
            plugins: Arc::new(RwLock::new(
                crate::plugin_manager::registry::PluginRegistry::new(),
            )),
            jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
            state_path: None,
            db: Arc::new(Mutex::new(conn)),
            library_root: Arc::new(link_library),
        },
        store: SessionStore::new(db_path.clone()),
        result_store: crate::plugin_manager::result_store::ResultStore::new(db_path),
        _root: root,
        source_dir: tempfile::tempdir().expect("source dir"),
    };

    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0015.JPG", 15);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, session_id);
    assert!(
        image
            .file_path
            .starts_with(&resolved(&real_library).display().to_string()),
        "the import stored the resolved path"
    );

    let (outcome, _) = delete_image_impl(&env.state, &env.store, image.id, true).expect("delete");
    assert!(
        !outcome.files_left,
        "the copy must be recognized and removed"
    );
    let project = env_session_project(&env, session_id);
    let session_dir =
        session_images_dir(&env.state.library_root, &project, &session_id.to_string());
    assert!(
        files_under(&session_dir).is_empty(),
        "copy removed from disk through the symlink"
    );
}

#[test]
fn e2e_move_refuses_a_row_pointing_at_the_users_original() {
    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    let original = write_jpeg(env.source_dir.path(), "DJI_0016.JPG", 16);

    let image_id = Uuid::new_v4();
    {
        let conn = env.state.db.lock().expect("db lock");
        let metadata = crate::modules::module_01::metadata_extractor::extract_metadata(&original)
            .expect("metadata");
        let image = flight_session::image_from_metadata(
            image_id,
            source_id,
            original.display().to_string(),
            &metadata,
        );
        flight_session::insert_image(&conn, &image).expect("row");
    }

    let refusal =
        move_image_impl(&env.state, &env.store, image_id, target_id).expect_err("refused");
    assert_eq!(refusal.code, "NOT_A_LIBRARY_COPY");
    assert!(original.exists(), "the user's file stays where it is");
    let conn = env.state.db.lock().expect("db lock");
    let row = flight_session::get_image(&conn, image_id).expect("row stays");
    assert_eq!(row.session_id, source_id, "the row did not move");
}

#[test]
fn e2e_get_image_metadata_reads_the_file_not_just_the_row() {
    let env = test_env();
    let session_id = env_session(&env);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0017.JPG", 17);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, session_id);

    let metadata = get_image_metadata_impl(&env.state, &env.store, image.id).expect("metadata");
    assert_eq!(metadata.width, Some(8), "the extractor read the file");
    assert_eq!(metadata.height, Some(8));

    let json = serde_json::to_value(&metadata).expect("json");
    assert!(json.get("gpsLatitude").is_some(), "camelCase for the panel");
    assert!(json.get("gps_latitude").is_none());
}

#[test]
fn e2e_copy_refuses_a_row_pointing_at_the_users_original() {
    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    let original = write_jpeg(env.source_dir.path(), "DJI_0018.JPG", 18);

    let image_id = Uuid::new_v4();
    {
        let conn = env.state.db.lock().expect("db lock");
        let metadata = crate::modules::module_01::metadata_extractor::extract_metadata(&original)
            .expect("metadata");
        let image = flight_session::image_from_metadata(
            image_id,
            source_id,
            original.display().to_string(),
            &metadata,
        );
        flight_session::insert_image(&conn, &image).expect("row");
    }

    let refusal =
        copy_image_impl(&env.state, &env.store, image_id, target_id).expect_err("refused");
    assert_eq!(refusal.code, "NOT_A_LIBRARY_COPY");
}

#[test]
fn e2e_delete_image_reclassifies_session_blur() {
    let env = test_env();
    let session_id = env_session(&env);
    let mut image_ids = Vec::new();
    let real_library = env.state.library_root.join("projects");
    std::fs::create_dir_all(&real_library).expect("projects dir");

    {
        let conn = env.state.db.lock().expect("db lock");
        // 1 mild outlier (score 50.0, above hard floor 20.0)
        let outlier_id = Uuid::new_v4();
        let outlier_path = real_library.join("outlier.jpg");
        std::fs::write(&outlier_path, b"test").expect("write file");
        let mut outlier = flight_session::image_from_metadata(
            outlier_id,
            session_id,
            outlier_path.display().to_string(),
            &crate::models::ImageMetadata::default(),
        );
        outlier.blur_score = Some(50.0);
        flight_session::insert_image(&conn, &outlier).expect("row");
        image_ids.push(outlier_id);

        // 5 sharp images with natural variance so stddev > 0
        let sharp_scores = [100.0, 120.0, 80.0, 110.0, 90.0];
        for (i, &score) in sharp_scores.iter().enumerate() {
            let id = Uuid::new_v4();
            let sharp_path = real_library.join(format!("sharp_{i}.jpg"));
            std::fs::write(&sharp_path, b"test").expect("write file");
            let mut sharp = flight_session::image_from_metadata(
                id,
                session_id,
                sharp_path.display().to_string(),
                &crate::models::ImageMetadata::default(),
            );
            sharp.blur_score = Some(score);
            flight_session::insert_image(&conn, &sharp).expect("row");
            image_ids.push(id);
        }
        env.store
            .reclassify_session_blur(
                session_id,
                crate::modules::module_01::blur_detection::classify_with_stats,
            )
            .expect("initial blur classification");

        let row = flight_session::get_image(&conn, outlier_id).expect("row");
        assert_eq!(
            row.is_blurry,
            Some(true),
            "outlier is blurry against 5 sharp images"
        );
    }

    // Delete the 5 sharp images
    for &id in &image_ids[1..] {
        delete_image_impl(&env.state, &env.store, id, true).expect("delete");
    }

    // The outlier is now the only image left; without the 5 sharp images, it is not an outlier
    let conn = env.state.db.lock().expect("db lock");
    let row = flight_session::get_image(&conn, image_ids[0]).expect("row");
    assert_eq!(
        row.is_blurry,
        Some(false),
        "after deleting sharp images, it is no longer an outlier"
    );
}

#[test]
fn e2e_image_listing_waits_for_a_move_to_commit() {
    use std::sync::mpsc;

    let env = test_env();
    let source = env_session(&env);
    let target = env_sibling_session(&env, source);
    let jpeg = write_jpeg(env.source_dir.path(), "moving.JPG", 24);
    import_images_impl(
        &env.state,
        &env.store,
        source,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .unwrap();
    let image = only_image(&env, source);

    std::thread::scope(|scope| {
        let (relocated, relocation_done) = mpsc::channel();
        let (resume, resume_move) = mpsc::channel();
        let state = &env.state;
        let store = &env.store;
        let mover = scope.spawn(move || {
            move_image_with(state, store, image.id, target, |from, to| {
                let path = crate::modules::module_01::import_io::relocate_image_file(from, to)?;
                relocated.send(()).unwrap();
                resume_move.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(path)
            })
        });

        relocation_done
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(!std::path::Path::new(&image.file_path).exists());

        let (listing_started, listing_ready) = mpsc::channel();
        let (listed, listing_done) = mpsc::channel();
        let store = &env.store;
        let reader = scope.spawn(move || {
            listing_started.send(()).unwrap();
            listed
                .send(get_images_by_session_impl(state, store, source))
                .unwrap();
        });
        listing_ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let while_moving = listing_done.recv_timeout(Duration::from_millis(150));
        resume.send(()).unwrap();

        assert!(matches!(while_moving, Err(mpsc::RecvTimeoutError::Timeout)));
        assert_eq!(mover.join().unwrap().unwrap(), source);
        assert!(listing_done
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap()
            .is_empty());
        reader.join().unwrap();
    });

    let images = get_images_by_session_impl(&env.state, &env.store, target).unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].id, image.id);
    assert!(std::path::Path::new(&images[0].file_path).is_file());
}

#[test]
fn e2e_move_image_discards_cached_thumbnail() {
    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    let jpeg = write_jpeg(env.source_dir.path(), "DJI_0019.JPG", 19);
    import_images_impl(
        &env.state,
        &env.store,
        source_id,
        &sources(&[jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image = only_image(&env, source_id);
    let cache_dir = env.state.library_root.join(".thumbs");

    // Generate thumbnail so it is present in the cache
    let thumb_key = crate::modules::module_01::thumbnail::thumbnail_cache_key(
        std::path::Path::new(&image.file_path),
    )
    .expect("thumb key");
    crate::modules::module_01::thumbnail::warm_thumbnail(
        std::path::Path::new(&image.file_path),
        &cache_dir,
    );
    let cache_file = cache_dir.join(format!("{thumb_key}.jpg"));
    assert!(cache_file.exists(), "thumbnail was created in cache");

    // Move image
    move_image_impl(&env.state, &env.store, image.id, target_id).expect("move");

    assert!(
        !cache_file.exists(),
        "thumbnail cache entry was removed after move"
    );
}

#[test]
fn e2e_thumbnail_image_refuses_file_outside_library() {
    let env = test_env();
    let outside_jpeg = write_jpeg(env.source_dir.path(), "outside.JPG", 20);
    let cache_dir = env.state.library_root.join(".thumbs");

    let err = crate::commands::image_preview::thumbnail_image_impl(
        &env.state,
        outside_jpeg.display().to_string(),
    )
    .expect_err("should refuse");
    assert_eq!(err.code, "NOT_A_LIBRARY_COPY");

    // Assert nothing was written to .thumbs
    if cache_dir.exists() {
        assert_eq!(
            std::fs::read_dir(&cache_dir).expect("read thumbs").count(),
            0,
            "no thumbnail written for non-library file"
        );
    }
}

// ---------------------------------------------------------------------------
// Deferred blur scoring as a background task
// ---------------------------------------------------------------------------

use crate::models::background_task::{TaskSnapshot, TaskState};
use crate::modules::module_01::blur_detection::BLUR_SCORE_LONG_EDGE_PX;
use crate::services::background_tasks::BackgroundTasks;

use super::background_tasks::run_blur_task_impl;

/// A JPEG at the scoring cap's long edge, so it is actually scored. `phase`
/// shifts the pattern so each file has distinct bytes (no duplicates); the
/// 16 px blocks give a 32 px period, so phases 0..32 never repeat.
fn write_scorable_jpeg(dir: &std::path::Path, name: &str, phase: u32) -> std::path::PathBuf {
    let path = dir.join(name);
    let image =
        image::RgbImage::from_fn(BLUR_SCORE_LONG_EDGE_PX, BLUR_SCORE_LONG_EDGE_PX, |x, y| {
            let v = if ((x + phase) / 16 + y / 16).is_multiple_of(2) {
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

fn queued(env: &TestEnv) -> i64 {
    env.state
        .db
        .lock()
        .expect("db lock")
        .query_row("SELECT COUNT(*) FROM blur_queue", [], |row| row.get(0))
        .expect("count queue")
}

#[test]
fn e2e_failed_blur_finalization_is_durable_and_retryable_without_scoring() {
    use crate::modules::module_01::blur_queue;

    let env = test_env();
    let session_id = env_session(&env);
    {
        let conn = env.state.db.lock().expect("db lock");
        blur_queue::queue_finalization(&conn, session_id).expect("queue finalization");
        conn.execute_batch(
            "CREATE TRIGGER fail_blur_finalize BEFORE DELETE ON blur_finalize_queue
             BEGIN SELECT RAISE(ABORT, 'injected finalize failure'); END;",
        )
        .expect("install failure trigger");
    }

    let tasks = BackgroundTasks::default();
    let failed = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
        .expect("task registration")
        .expect("durable work exists");
    assert_eq!(failed.state, TaskState::Failed);
    assert!(
        blur_queue::finalization_pending(&env.state.db.lock().expect("db lock"), session_id)
            .expect("marker remains")
    );

    let failed_again = run_blur_task_impl(
        &env.state.db,
        &env.store,
        &BackgroundTasks::default(),
        session_id,
        |_| {},
    )
    .expect("second task registration")
    .expect("failed finalization remains queued");
    assert_eq!(failed_again.state, TaskState::Failed);

    env.state
        .db
        .lock()
        .expect("db lock")
        .execute_batch("DROP TRIGGER fail_blur_finalize")
        .expect("remove failure trigger");
    let retried = run_blur_task_impl(
        &env.state.db,
        &env.store,
        &BackgroundTasks::default(),
        session_id,
        |_| {},
    )
    .expect("retry")
    .expect("pending finalization retried");
    assert_eq!(retried.state, TaskState::Done);
    assert!(
        !blur_queue::finalization_pending(&env.state.db.lock().expect("db lock"), session_id)
            .expect("marker cleared")
    );
    assert!(run_blur_task_impl(
        &env.state.db,
        &env.store,
        &BackgroundTasks::default(),
        session_id,
        |_| {}
    )
    .expect("empty queue after retry")
    .is_none());
}

#[test]
fn e2e_finalization_only_pass_picks_up_work_queued_during_finalization() {
    use crate::modules::module_01::blur_queue;

    let env = test_env();
    let session_id = env_session(&env);
    write_scorable_jpeg(env.source_dir.path(), "DJI_0042.JPG", 42);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import JPEG");
    let image_id = {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_images_by_session(&conn, session_id).expect("images")[0].id
    };
    {
        let conn = env.state.db.lock().expect("db lock");
        conn.execute(
            "DELETE FROM blur_queue WHERE image_id = ?1",
            [image_id.to_string()],
        )
        .expect("make this finalization-only initially");
        blur_queue::queue_finalization(&conn, session_id).expect("queue finalization");
        conn.execute_batch(&format!(
            "CREATE TABLE test_blur_queue_gate (armed INTEGER NOT NULL);
             INSERT INTO test_blur_queue_gate VALUES (1);
             CREATE TRIGGER add_work_during_finalize AFTER DELETE ON blur_finalize_queue
             WHEN (SELECT armed FROM test_blur_queue_gate) = 1
             BEGIN
               UPDATE test_blur_queue_gate SET armed = 0;
               INSERT INTO blur_queue(image_id, session_id, queued_at)
                 VALUES ('{image_id}', '{session_id}', 'now');
             END;",
        ))
        .expect("install one-shot work trigger");
    }

    let finished = run_blur_task_impl(
        &env.state.db,
        &env.store,
        &BackgroundTasks::default(),
        session_id,
        |_| {},
    )
    .expect("task runs")
    .expect("task had finalization work");
    assert_eq!(finished.state, TaskState::Done);
    assert_eq!((finished.done, finished.total), (1, 1));
    assert_eq!(
        queued(&env),
        0,
        "late queue insertion was drained in same run"
    );
}

#[test]
fn e2e_import_then_blur_task_scores_every_image_and_reports_progress() {
    let env = test_env();
    let session_id = env_session(&env);
    for n in 0..3 {
        write_scorable_jpeg(env.source_dir.path(), &format!("DJI_000{n}.JPG"), n);
    }
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(queued(&env), 3, "the import queues instead of scoring");

    let tasks = BackgroundTasks::default();
    let events: Mutex<Vec<TaskSnapshot>> = Mutex::new(Vec::new());
    let finished = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |snapshot| {
        events.lock().expect("events").push(snapshot.clone());
    })
    .expect("task runs")
    .expect("there was work");

    assert_eq!(finished.state, TaskState::Done);
    assert_eq!(
        (finished.done, finished.total, finished.unscorable),
        (3, 3, 0)
    );
    assert!(finished.finished_at.is_some());
    assert_eq!(finished.session_name, "e2e");

    let events = events.into_inner().expect("events");
    assert_eq!(
        events.first().expect("start event").state,
        TaskState::Running
    );
    assert_eq!(events.first().expect("start event").done, 0);
    assert_eq!(events.last().expect("end event").state, TaskState::Done);
    assert!(
        events.windows(2).all(|pair| pair[0].done <= pair[1].done),
        "progress never moves backwards: {:?}",
        events.iter().map(|e| e.done).collect::<Vec<_>>()
    );
    assert_eq!(tasks.list().len(), 1);

    assert_eq!(queued(&env), 0);
    let conn = env.state.db.lock().expect("db lock");
    let rows = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    assert!(rows.iter().all(|row| row.blur_score.is_some()));
    assert!(rows.iter().all(|row| row.is_blurry.is_some()));
    drop(conn);

    // Nothing left: a second run is a no-op and registers no task.
    assert!(
        run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
            .expect("second run")
            .is_none()
    );
    assert_eq!(tasks.list().len(), 1);
}

#[test]
fn e2e_upgrading_an_already_imported_jpeg_fills_exposure_for_the_ui() {
    let env = test_env();
    let session_id = env_session(&env);
    let small_jpeg = env.source_dir.path().join("overexposed.jpg");
    image::GrayImage::from_pixel(32, 32, image::Luma([255]))
        .save(&small_jpeg)
        .expect("create JPEG");
    let missing_jpeg = write_jpeg(env.source_dir.path(), "missing.jpg", 17);
    let report = import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[small_jpeg, missing_jpeg]),
        false,
        |_, _, _| {},
    )
    .expect("import JPEG");
    assert_eq!(report.imported_image_ids.len(), 2);

    {
        let conn = env.state.db.lock().expect("db lock");
        let missing_path: String = conn
            .query_row(
                "UPDATE image SET blur_score = 42 WHERE source_path LIKE '%missing.jpg'
                 RETURNING file_path",
                [],
                |row| row.get(0),
            )
            .expect("record a pre-existing blur score");
        std::fs::remove_file(missing_path).expect("simulate missing JPEG");
        conn.execute_batch(
            "DELETE FROM blur_queue;
             DELETE FROM blur_finalize_queue;
             DELETE FROM schema_migration WHERE name = 'image_exposure_backfill_v1';",
        )
        .expect("simulate JPEG already processed before exposure scoring");
        flight_session::init_schema(&conn).expect("upgrade");
        flight_session::init_schema(&conn).expect("repeat upgrade");
    }
    assert_eq!(queued(&env), 2);
    run_blur_task_impl(
        &env.state.db,
        &env.store,
        &BackgroundTasks::default(),
        session_id,
        |_| {},
    )
    .expect("run backfill")
    .expect("backfill work");

    let rows = get_images_by_session_impl(&env.state, &env.store, session_id)
        .expect("read images through the command");
    let rows = serde_json::to_value(rows).expect("serializable image rows");
    assert!(rows[0]["exposureStatus"].is_null());
    assert_eq!(rows[0]["blurScore"], 42.0);
    assert_eq!(rows[1]["exposureStatus"], "over");
    assert!(rows[1]["blurScore"].is_null());
    flight_session::init_schema(&env.state.db.lock().expect("db lock")).expect("repeat upgrade");
    assert_eq!(queued(&env), 0);
}

#[test]
fn e2e_cancelling_a_blur_task_keeps_the_rest_queued_for_the_next_launch() {
    let env = test_env();
    let session_id = env_session(&env);
    for n in 0..12 {
        write_scorable_jpeg(env.source_dir.path(), &format!("DJI_{n:04}.JPG"), n);
    }
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let tasks = BackgroundTasks::default();
    // The UI's Batalkan button: cancel as soon as the first image finishes.
    let finished = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |snapshot| {
        if snapshot.done >= 1 {
            tasks.cancel(&snapshot.id).expect("task is registered");
        }
    })
    .expect("task runs")
    .expect("there was work");

    assert_eq!(finished.state, TaskState::Cancelled);
    assert!(finished.done >= 1 && finished.done < 12, "{finished:?}");
    assert_eq!(
        queued(&env),
        12 - finished.done as i64,
        "the rest stays queued"
    );

    // "Next launch": the resume path runs the same function and finishes it.
    let resumed = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
        .expect("resumed run")
        .expect("work remained");
    assert_eq!(resumed.state, TaskState::Done);
    assert_eq!(queued(&env), 0);
}

#[test]
fn e2e_images_imported_while_a_task_runs_are_scored_by_the_same_loop() {
    let env = test_env();
    let session_id = env_session(&env);
    for n in 0..4 {
        write_scorable_jpeg(env.source_dir.path(), &format!("DJI_000{n}.JPG"), n);
    }
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("first import");

    let later_dir = tempfile::tempdir().expect("second source dir");
    for n in 0..2 {
        write_scorable_jpeg(later_dir.path(), &format!("DJI_01{n}.JPG"), 20 + n);
    }
    let injected = std::sync::atomic::AtomicBool::new(false);
    let tasks = BackgroundTasks::default();
    // A second import lands while the first task is still running: its
    // `spawn_blur_tasks` would be refused (one live task per session), so the
    // running loop must pick the new rows up itself.
    run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |snapshot| {
        if snapshot.done >= 1 && !injected.swap(true, std::sync::atomic::Ordering::SeqCst) {
            import_images_impl(
                &env.state,
                &env.store,
                session_id,
                &sources(&[later_dir.path().to_path_buf()]),
                true,
                |_, _, _| {},
            )
            .expect("import during the task");
        }
    })
    .expect("task runs")
    .expect("there was work");

    assert!(injected.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(queued(&env), 0, "the late rows were scored too");
    let conn = env.state.db.lock().expect("db lock");
    let rows = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|row| row.blur_score.is_some()));
}

#[test]
fn e2e_moving_or_copying_an_unscored_image_keeps_it_pending() {
    use crate::modules::module_01::blur_queue;

    let env = test_env();
    let source_id = env_session(&env);
    let target_id = env_sibling_session(&env, source_id);
    write_scorable_jpeg(env.source_dir.path(), "DJI_0001.JPG", 1);
    write_scorable_jpeg(env.source_dir.path(), "DJI_0002.JPG", 2);
    import_images_impl(
        &env.state,
        &env.store,
        source_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");
    let mut rows = {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_images_by_session(&conn, source_id).expect("rows")
    };
    rows.sort_by(|a, b| a.file_path.cmp(&b.file_path));

    // Move one image, copy the other, before any score exists.
    move_image_impl(&env.state, &env.store, rows[0].id, target_id).expect("move");
    copy_image_impl(&env.state, &env.store, rows[1].id, target_id).expect("copy");

    let conn = env.state.db.lock().expect("db lock");
    let in_source = blur_queue::pending_for_session(&conn, source_id).expect("source queue");
    let in_target = blur_queue::pending_for_session(&conn, target_id).expect("target queue");
    assert_eq!(
        in_source.len(),
        1,
        "the copied original stays pending in its session"
    );
    assert_eq!(
        in_target.len(),
        2,
        "the moved image and the copy are pending in the target"
    );
    let mut pending = blur_queue::pending_sessions(&conn).expect("pending sessions");
    pending.sort();
    let mut expected = vec![source_id, target_id];
    expected.sort();
    assert_eq!(pending, expected);
    drop(conn);

    // Scoring the target session scores the moved image and the copy.
    let tasks = BackgroundTasks::default();
    let done = run_blur_task_impl(&env.state.db, &env.store, &tasks, target_id, |_| {})
        .expect("target task")
        .expect("work");
    assert_eq!((done.state, done.done), (TaskState::Done, 2));
}

#[test]
fn e2e_a_dng_only_session_reports_the_skip_as_a_single_finished_pass() {
    let env = test_env();
    let session_id = env_session(&env);
    write_dng(env.source_dir.path(), "DJI_0001.DNG", 4000, 3000);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(queued(&env), 0, "a standalone dng is never queued");

    let tasks = BackgroundTasks::default();
    let finished = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
        .expect("task runs")
        .expect("a skip-only pass still registers a task");

    assert_eq!(
        (finished.state, finished.total, finished.skipped),
        (TaskState::Done, 0, 1)
    );
    assert!(finished.finished_at.is_some());
    // Exactly one task: the loop in `run_blur_task_impl` must not keep
    // re-registering a skip-only pass forever.
    assert_eq!(tasks.list().len(), 1);
}

#[test]
fn e2e_a_mixed_session_reports_jpegs_scored_and_dngs_skipped_separately() {
    let env = test_env();
    let session_id = env_session(&env);
    for n in 0..2 {
        write_scorable_jpeg(env.source_dir.path(), &format!("DJI_000{n}.JPG"), n);
    }
    write_dng(env.source_dir.path(), "DJI_0099.DNG", 4000, 3000);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(queued(&env), 2, "only the jpegs are queued");

    let tasks = BackgroundTasks::default();
    let finished = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
        .expect("task runs")
        .expect("there was work");

    assert_eq!(
        (
            finished.state,
            finished.done,
            finished.total,
            finished.skipped
        ),
        (TaskState::Done, 2, 2, 1)
    );
}

#[test]
fn e2e_dngs_imported_after_their_jpegs_are_scored_link_retroactively_and_are_not_skipped() {
    use crate::modules::module_01::blur_queue;

    // Reproduces the reported bug: JPEGs imported and scored first, their
    // matching-stem DNGs imported later in a separate batch. Before
    // retroactive linking, every one of those DNGs looked standalone and the
    // background panel reported them all as skipped, even though their
    // names obviously matched a JPEG already in the session.
    let env = test_env();
    let session_id = env_session(&env);
    let names = ["DJI-Mavic-3-Pro", "Ricoh-GR-III", "Pixel_6_pro", "iPhone_8"];
    for (n, name) in names.iter().enumerate() {
        write_scorable_jpeg(env.source_dir.path(), &format!("{name}.JPG"), n as u32);
    }
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("jpeg import");

    let tasks = BackgroundTasks::default();
    let jpeg_pass = run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
        .expect("jpeg scoring task runs")
        .expect("there was work");
    assert_eq!(
        (jpeg_pass.state, jpeg_pass.done, jpeg_pass.skipped),
        (TaskState::Done, 4, 0)
    );

    let dng_dir = tempfile::tempdir().expect("dng dir");
    for (n, name) in names.iter().enumerate() {
        // Distinct dimensions per file: identical bytes would trip the
        // content-hash duplicate check and only the first dng would import.
        write_dng(
            dng_dir.path(),
            &format!("{name}.DNG"),
            4000 + n as u32,
            3000,
        );
    }
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[dng_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("dng import");

    let conn = env.state.db.lock().expect("db lock");
    let rows = flight_session::get_images_by_session(&conn, session_id).expect("rows");
    assert_eq!(rows.len(), 8);
    let dng_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.format.as_deref() == Some("dng"))
        .collect();
    assert_eq!(dng_rows.len(), 4);
    for dng in &dng_rows {
        assert!(
            dng.raw_sibling_id.is_some(),
            "every dng must have linked to its matching-stem jpeg: {dng:?}"
        );
        assert_eq!(
            dng.analysis_ready,
            Some(true),
            "a retroactively linked dng is analysis-ready"
        );
        // Linking happens at import time and mirrors the jpeg's existing
        // score immediately — it does not wait for a scoring pass.
        assert!(
            dng.blur_score.is_some(),
            "the jpeg was already scored, so the mirrored score should be immediate: {dng:?}"
        );
    }
    drop(conn);

    // No images were newly queued (dngs are never queued) and nothing is
    // standalone, so there is nothing left to report.
    assert_eq!(
        blur_queue::standalone_dng_count(&env.state.db.lock().expect("db lock"), session_id)
            .expect("count"),
        0
    );
    assert!(
        run_blur_task_impl(&env.state.db, &env.store, &tasks, session_id, |_| {})
            .expect("second task run")
            .is_none(),
        "nothing left to score or report once every dng is linked"
    );
}

// ---------------------------------------------------------------------------
// Module 2 — Bulk Status Toggle & Batch Plugin Execution E2E Tests
// ---------------------------------------------------------------------------

fn make_e2e_python_plugin(
    root: &std::path::Path,
    id: &str,
    name: &str,
    enabled: bool,
    script_body: &str,
    parameters_raw: serde_json::Value,
    custom_parameters: serde_json::Value,
) -> crate::plugin_manager::models::PluginBundle {
    use crate::plugin_manager::models::{
        InputsSpec, PluginBundle, PluginExecutionConfig, PluginManifest, PluginMetadata,
        PluginRuntime,
    };

    let plugin_dir = root.join(id);
    std::fs::create_dir_all(&plugin_dir).expect("plugin dir");
    std::fs::write(plugin_dir.join("main.py"), script_body).expect("plugin script");

    PluginBundle {
        install_path: plugin_dir,
        manifest: PluginManifest {
            schema: None,
            manifest_version: 1,
            metadata: PluginMetadata {
                id: id.to_string(),
                name: name.to_string(),
                version: "1.0.0".to_string(),
                author: Some("E2E".to_string()),
                license: None,
                description: format!("E2E plugin {name}"),
                category: Some("Vegetation".to_string()),
                tags: vec![],
                min_core_version: None,
            },
            runtime: PluginRuntime {
                runtime_type: "python".to_string(),
                entrypoint: "main.py".to_string(),
                min_python_version: None,
                dependencies_file: None,
                healthcheck_flag: Some("--healthcheck".to_string()),
            },
            execution: Some(PluginExecutionConfig {
                timeout_seconds: 15,
                provides_output_dir_arg: false,
                concurrency: "single".to_string(),
                gpu: None,
            }),
            assets: vec![],
            consumes: vec![],
        },
        inputs_spec: InputsSpec {
            granularity: "single_image".to_string(),
            supported_mime_types: vec!["image/jpeg".to_string(), "image/png".to_string()],
            requires_metadata: vec![],
            optional_metadata: vec![],
            supports_aoi: false,
            aoi_format: None,
        },
        inputs_raw: serde_json::json!({}),
        parameters_raw,
        outputs_raw: serde_json::json!({}),
        enabled,
        health_status: "healthy".to_string(),
        custom_parameters,
    }
}

#[tokio::test]
async fn e2e_set_plugins_status_persists_atomically_to_state_yaml() {
    use super::plugin_batch::set_plugins_status_impl;
    use crate::plugin_manager::lifecycle::load_plugin_state;

    let mut env = test_env();
    let plugins_root = tempfile::tempdir().expect("plugins root");
    let state_path = plugins_root.path().join("plugin_state.yaml");
    env.state.state_path = Some(state_path.clone());

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "alpha-plugin",
            "Alpha",
            true,
            "print('ok')\n",
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "beta-plugin",
            "Beta",
            true,
            "print('ok')\n",
            serde_json::json!([]),
            serde_json::json!({}),
        ));
    }

    // Disable both in one atomic operation
    let summaries = set_plugins_status_impl(
        &env.state,
        &["alpha-plugin".to_string(), "beta-plugin".to_string()],
        false,
    )
    .await
    .expect("bulk disable succeeds");
    assert_eq!(summaries.len(), 2);
    assert!(summaries.iter().all(|s| !s.enabled));

    let persisted = load_plugin_state(&state_path).expect("state yaml saved");
    assert!(!persisted.plugins["alpha-plugin"].enabled);
    assert!(!persisted.plugins["beta-plugin"].enabled);

    // Rejecting an unknown plugin must leave state unchanged
    let err = set_plugins_status_impl(
        &env.state,
        &["alpha-plugin".to_string(), "does-not-exist".to_string()],
        true,
    )
    .await
    .expect_err("unknown plugin must fail");
    assert_eq!(err.code, "PLUGIN_NOT_FOUND");
    let still_disabled = load_plugin_state(&state_path).expect("state yaml intact");
    assert!(!still_disabled.plugins["alpha-plugin"].enabled);
}

#[tokio::test]
async fn e2e_plugin_batch_project_scope_stores_metrics_publishes_idempotent_layers_and_skips_dng() {
    use crate::commands::publish::MapPersistTarget;
    use crate::modules::module_03::sp_result::sqlite_store::get_saved_spatial_results_scoped;
    use crate::modules::module_03::tests::test_db::open_in_memory_orm_db;
    use crate::modules::module_11::dashboard::build_project_dashboard;
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    {
        let conn = env.state.db.lock().expect("db lock");
        crate::modules::module_09::migrate_plot_schema(&conn).expect("plot schema");
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn)
            .expect("indicator schema");
        crate::modules::module_10::comparisons::migrate_comparison_schema(&conn)
            .expect("comparison schema");
    }
    env.result_store.migrate().expect("result schema");

    let project = env
        .store
        .create_project("Kebun Utara".into(), None)
        .expect("project");
    let s1 = env
        .store
        .create_session(project.id, Some("Sesi Pagi".into()))
        .expect("session 1");
    let s2 = env
        .store
        .create_session(project.id, Some("Sesi Sore".into()))
        .expect("session 2");

    // Session 1: paired JPG + DNG plus 1 standalone DNG
    let src_s1 = tempfile::tempdir().expect("src s1");
    write_jpeg(src_s1.path(), "DJI_0001.JPG", 10);
    write_dng(src_s1.path(), "DJI_0001.DNG", 4000, 3000);
    write_dng(src_s1.path(), "DJI_0099.DNG", 4001, 3000);
    import_images_impl(
        &env.state,
        &env.store,
        s1.id,
        &sources(&[src_s1.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import s1");

    // Session 2: 2 standalone JPEGs
    let src_s2 = tempfile::tempdir().expect("src s2");
    write_jpeg(src_s2.path(), "DJI_0002.JPG", 20);
    write_jpeg(src_s2.path(), "DJI_0003.JPG", 30);
    import_images_impl(
        &env.state,
        &env.store,
        s2.id,
        &sources(&[src_s2.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import s2");

    let plugins_root = tempfile::tempdir().expect("plugins root");

    // Plugin A: verifies merged custom default threshold=0.42 and emits BOTH a
    // GeoJSON vector artifact and a georeferenced PNG raster overlay artifact
    let veg_script = r#"
import base64, json, pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
assert "0.42" in text, f"expected custom default threshold 0.42 in payload:\n{text}"
geojson_path = out_path.parent / "zonation.geojson"
geojson_path.write_text(json.dumps({
    "type": "FeatureCollection",
    "features": [{
        "type": "Feature",
        "geometry": {
            "type": "Polygon",
            "coordinates": [[[106.8, -6.2], [106.81, -6.2], [106.81, -6.19], [106.8, -6.2]]]
        },
        "properties": {"cell_id": "c1", "coverage_percentage": 68.5}
    }]
}))
mask_path = out_path.parent / "vegetation_mask.png"
# Valid 1x1 transparent PNG
mask_path.write_bytes(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 8\n"
    "metrics:\n"
    "  coverage_percentage: 68.5\n"
    "artifacts:\n"
    "  coverage_zonation:\n"
    f"    file_path: \"{geojson_path.as_posix()}\"\n"
    "    format: \"application/geo+json\"\n"
    "  vegetation_mask:\n"
    f"    file_path: \"{mask_path.as_posix()}\"\n"
    "    format: \"image/png\"\n"
    "    bounds: [106.8, -6.2, 106.81, -6.19]\n"
    "error: null\n"
)
"#;

    // Plugin B: succeeds with 0 map features (no artifacts), still records tree_count: 0 in SQLite
    let zero_tree_script = r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  tree_count: 0\n"
    "artifacts: {}\n"
    "error: null\n"
)
"#;

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "veg-coverage",
            "Vegetation Coverage",
            true,
            veg_script,
            serde_json::json!([
                { "name": "threshold", "type": "number", "default": 0.15 }
            ]),
            serde_json::json!({ "threshold": 0.42 }),
        ));
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "tree-counter",
            "Tree Counter",
            true,
            zero_tree_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "disabled-plugin",
            "Disabled",
            false,
            "raise SystemExit(1)\n",
            serde_json::json!([]),
            serde_json::json!({}),
        ));
    }

    let map_dir = tempfile::tempdir().expect("map storage");
    let orm_db = Arc::new(Mutex::new(open_in_memory_orm_db()));
    {
        use crate::modules::module_03::tests::test_db::seed_project_and_sessions;
        let mut orm_conn = orm_db.lock().expect("orm lock");
        seed_project_and_sessions(
            &mut orm_conn,
            &project.id.to_string(),
            &[
                (&s1.id.to_string(), "Sesi Pagi"),
                (&s2.id.to_string(), "Sesi Sore"),
            ],
        );
    }
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::clone(&orm_db),
    };
    let tasks = BackgroundTasks::default();

    let first_run = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Project {
                project_id: project.id,
            },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect("first project batch runs");

    assert_eq!(
        first_run.kind,
        crate::models::background_task::TaskKind::PluginBatch
    );
    assert_eq!(first_run.state, TaskState::Done);
    assert_eq!(first_run.total, 6, "3 analysable JPEGs x 2 enabled plugins");
    assert_eq!(first_run.done, 6);
    assert_eq!(first_run.unscorable, 0);
    assert_eq!(first_run.skipped, 1, "1 standalone DNG skipped");

    // Verify SQLite metrics and Module 11 Dashboard aggregation
    {
        let conn = env.state.db.lock().expect("db lock");
        let dashboard = build_project_dashboard(&conn, &project.id.to_string()).expect("dashboard");
        assert_eq!(dashboard.plugin_results, 6);
        assert_eq!(dashboard.plugins.len(), 2);

        let s1_images = flight_session::get_images_by_session(&conn, s1.id).expect("s1 imgs");
        let jpg_s1 = s1_images
            .iter()
            .find(|img| img.format.as_deref() == Some("jpeg"))
            .expect("jpeg in s1");
        let stored = env
            .result_store
            .latest_for_image(&jpg_s1.id.to_string())
            .expect("stored results");
        assert_eq!(stored.len(), 2);
        let tree_row = stored
            .iter()
            .find(|r| r.plugin_id == "tree-counter")
            .expect("zero-feature tree result stored");
        assert_eq!(tree_row.metrics["tree_count"], 0);
    }

    // Verify 6 per-image spatial layers were created (3 GeoJSON + 3 PNG overlays) with structured names
    let layers_after_first = {
        let mut orm_conn = orm_db.lock().expect("orm lock");
        get_saved_spatial_results_scoped(&mut orm_conn, None, true).expect("saved layers")
    };
    assert_eq!(layers_after_first.len(), 6);
    assert!(layers_after_first.iter().any(|layer| layer.layer_name
        == "Vegetation Coverage · Sesi Pagi · DJI_0001.JPG · coverage_zonation"));
    assert!(layers_after_first.iter().any(|layer| layer.layer_name
        == "Vegetation Coverage · Sesi Pagi · DJI_0001.JPG · vegetation_mask"));

    // Re-running the same Project batch must update layers in place without duplicating them
    let second_run = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Project {
                project_id: project.id,
            },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect("second project batch runs");
    assert_eq!(second_run.state, TaskState::Done);

    let layers_after_second = {
        let mut orm_conn = orm_db.lock().expect("orm lock");
        get_saved_spatial_results_scoped(&mut orm_conn, None, true).expect("saved layers")
    };
    assert_eq!(
        layers_after_second.len(),
        6,
        "re-run must overwrite deterministic per-image vector & raster layers without duplicating"
    );

    // Single-image scope: standalone DNG is rejected; paired DNG resolves to its JPEG sibling
    let (standalone_dng_id, paired_dng_id) = {
        let conn = env.state.db.lock().expect("db lock");
        let s1_images = flight_session::get_images_by_session(&conn, s1.id).expect("s1 imgs");
        let standalone = s1_images
            .iter()
            .find(|img| img.format.as_deref() == Some("dng") && img.raw_sibling_id.is_none())
            .expect("standalone dng")
            .id;
        let paired = s1_images
            .iter()
            .find(|img| img.format.as_deref() == Some("dng") && img.raw_sibling_id.is_some())
            .expect("paired dng")
            .id;
        (standalone, paired)
    };

    let standalone_err = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Image {
                image_id: standalone_dng_id,
            },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect_err("standalone DNG single-image run must reject");
    assert_eq!(standalone_err.code, "NO_ANALYSABLE_IMAGES");

    let paired_run = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Image {
                image_id: paired_dng_id,
            },
            plugin_ids: Some(vec!["veg-coverage".to_string()]),
        },
        |_| {},
    )
    .await
    .expect("paired DNG resolves to JPEG sibling");
    assert_eq!(paired_run.state, TaskState::Done);
    assert_eq!(paired_run.total, 1);
    let layers_after_paired = {
        let mut orm_conn = orm_db.lock().expect("orm lock");
        get_saved_spatial_results_scoped(&mut orm_conn, None, true).expect("saved layers")
    };
    assert_eq!(
        layers_after_paired.len(),
        6,
        "paired DNG run updates its JPEG sibling's deterministic layers without adding duplicates"
    );
}

#[tokio::test]
async fn e2e_plugin_batch_isolates_failing_plugin_and_reports_warn() {
    use crate::commands::publish::MapPersistTarget;
    use crate::modules::module_03::tests::test_db::open_in_memory_orm_db;
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "IMG_1.JPG", 5);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let ok_script = r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
exec_id = re.search(r"^execution_id:\s*(\S+)", in_path.read_text(), re.MULTILINE).group(1)
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 2\n"
    "metrics:\n"
    "  ok: 1\n"
    "artifacts: {}\n"
    "error: null\n"
)
"#;
    let crash_script = "import sys\nsys.stderr.write('simulated crash\\n')\nsys.exit(2)\n";

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "ok-plugin",
            "OK Plugin",
            true,
            ok_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "crash-plugin",
            "Crash Plugin",
            true,
            crash_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
    }

    let map_dir = tempfile::tempdir().expect("map storage");
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::new(Mutex::new(open_in_memory_orm_db())),
    };
    let tasks = BackgroundTasks::default();

    let snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect("batch completes with warn");

    assert_eq!(snapshot.state, TaskState::Warn);
    assert_eq!(snapshot.total, 2);
    assert_eq!(snapshot.done, 2);
    assert_eq!(snapshot.unscorable, 1);
    assert!(snapshot.error.is_some());

    // Confirm the succeeding plugin still stored its metrics
    let conn = env.state.db.lock().expect("db lock");
    let imgs = flight_session::get_images_by_session(&conn, session_id).expect("imgs");
    let stored = env
        .result_store
        .latest_for_image(&imgs[0].id.to_string())
        .expect("stored results");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].plugin_id, "ok-plugin");
}

#[tokio::test]
async fn e2e_plugin_batch_cancellation_aborts_running_job_and_reports_cancelled() {
    use crate::commands::publish::MapPersistTarget;
    use crate::modules::module_03::tests::test_db::open_in_memory_orm_db;
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "SLOW_1.JPG", 1);
    write_jpeg(env.source_dir.path(), "SLOW_2.JPG", 2);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let slow_script = "import time\ntime.sleep(10)\n";
    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "slow-plugin",
            "Slow Plugin",
            true,
            slow_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
    }

    let map_dir = tempfile::tempdir().expect("map storage");
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::new(Mutex::new(open_in_memory_orm_db())),
    };
    let tasks = BackgroundTasks::default();
    let tasks_for_cancel = tasks.clone();

    let cancel_trigger = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        for task in tasks_for_cancel.list() {
            if task.kind == crate::models::background_task::TaskKind::PluginBatch {
                let _ = tasks_for_cancel.cancel(&task.id);
            }
        }
    });

    let started = std::time::Instant::now();
    let snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect("cancelled batch resolves cleanly");
    let _ = cancel_trigger.await;

    assert_eq!(snapshot.state, TaskState::Cancelled);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "cancellation must terminate the running plugin subprocess promptly"
    );
}

#[test]
fn e2e_published_layers_survive_deleting_their_run_folder_but_image_results_stay_referenced() {
    use crate::commands::publish::{publish_plugin_run_with_target, MapPersistTarget};
    use crate::modules::module_03::sp_result::sqlite_store::get_saved_spatial_result;
    use crate::modules::module_03::tests::test_db::{
        open_in_memory_orm_db, seed_project_and_sessions,
    };
    use crate::plugin_manager::executor::sweep_stale_job_dirs;

    let env = test_env();
    env.result_store.migrate().expect("result schema");
    let map_dir = tempfile::tempdir().expect("map storage");
    let orm_db = Arc::new(Mutex::new(open_in_memory_orm_db()));
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::clone(&orm_db),
    };
    let project_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    seed_project_and_sessions(
        &mut orm_db.lock().expect("orm lock"),
        &project_id,
        &[(&session_id, "E2E session")],
    );

    let runs = tempfile::tempdir().expect("plugin_runs");
    let write_run = |name: &str| {
        let dir = runs.path().join(name);
        std::fs::create_dir_all(&dir).expect("run folder");
        std::fs::write(dir.join("mask.png"), b"png-bytes").expect("png");
        std::fs::write(
            dir.join("zones.geojson"),
            serde_json::json!({
                "type": "FeatureCollection",
                "features": [{ "type": "Feature",
                    "geometry": { "type": "Point", "coordinates": [106.8, -6.2] },
                    "properties": { "zone": "a" } }]
            })
            .to_string(),
        )
        .expect("geojson");
        dir
    };
    let result_for = |dir: &std::path::Path, execution_id: &str| {
        serde_json::json!({
            "execution_id": execution_id,
            "metrics": { "coverage": 0.5 },
            "artifacts": {
                "mask": { "file_path": dir.join("mask.png").to_string_lossy(),
                          "format": "image/png", "bounds": [106.0, -6.3, 106.1, -6.2] },
                "zones": { "file_path": dir.join("zones.geojson").to_string_lossy(),
                           "format": "application/geo+json" }
            }
        })
    };

    // An AOI run: its layers must not depend on the run folder afterwards.
    let aoi_dir = write_run("exec_20261101_aoirun_1");
    let aoi_layers = publish_plugin_run_with_target(
        None,
        &env.result_store,
        &map_target,
        &result_for(&aoi_dir, "exec_20261101_aoirun_1"),
        None,
        Some("img-aoi"),
        None,
        Some(&session_id),
        Some("vegetation"),
        Some("aoi-1"),
        Some("AOI 1"),
        None,
    )
    .expect("AOI publish");
    assert_eq!(aoi_layers.len(), 2);
    std::fs::remove_dir_all(&aoi_dir).expect("delete the run folder");
    for layer in &aoi_layers {
        let loaded =
            get_saved_spatial_result(&mut orm_db.lock().expect("orm lock"), &layer.layer_id)
                .expect("layer still loads without its run folder");
        assert!(!loaded.spatial_results.is_empty());
    }
    let overlays: Vec<_> = std::fs::read_dir(map_dir.path().join("overlays"))
        .expect("overlays folder")
        .flatten()
        .collect();
    assert_eq!(overlays.len(), 1, "the PNG was copied into map storage");

    // A whole-image run: its artifacts are referenced, so the sweep keeps it.
    let image_dir = write_run("exec_20261101_imagerun_2");
    let unreferenced_dir = write_run("exec_20261101_orphan_3");
    publish_plugin_run_with_target(
        None,
        &env.result_store,
        &map_target,
        &result_for(&image_dir, "exec_20261101_imagerun_2"),
        None,
        Some("img-full"),
        None,
        Some(&session_id),
        Some("vegetation"),
        None,
        None,
        None,
    )
    .expect("image publish");

    // Zero retention: every unreferenced run folder is old enough to delete.
    let removed = sweep_stale_job_dirs(
        &env.result_store,
        &[runs.path().to_path_buf()],
        Duration::ZERO,
    );
    assert_eq!(removed, 1, "only the unreferenced run folder is removed");
    assert!(!unreferenced_dir.exists());
    assert!(
        image_dir.join("mask.png").exists(),
        "a referenced run folder survives the sweep"
    );
}

#[test]
fn e2e_deterministic_vector_layer_overwrite_prunes_stale_features() {
    use crate::commands::publish::{publish_plugin_run_with_target, MapPersistTarget};
    use crate::modules::module_03::sp_result::sqlite_store::get_saved_spatial_result;
    use crate::modules::module_03::tests::test_db::open_in_memory_orm_db;

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let map_dir = tempfile::tempdir().expect("map storage");
    let orm_db = Arc::new(Mutex::new(open_in_memory_orm_db()));
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::clone(&orm_db),
    };
    let artifact_dir = tempfile::tempdir().expect("artifact dir");
    let image_id = Uuid::new_v4().to_string();
    let project_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    let plugin_id = "tree-detection-counting";

    {
        use crate::modules::module_03::tests::test_db::seed_project_and_sessions;
        let mut orm_conn = orm_db.lock().expect("orm lock");
        seed_project_and_sessions(&mut orm_conn, &project_id, &[(&session_id, "E2E session")]);
    }

    let geojson_run1 = artifact_dir.path().join("run1.geojson");
    std::fs::write(
        &geojson_run1,
        serde_json::json!({
            "type": "FeatureCollection",
            "features": [
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [106.801, -6.201] }, "properties": { "tree_id": "t1" } },
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [106.802, -6.202] }, "properties": { "tree_id": "t2" } },
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [106.803, -6.203] }, "properties": { "tree_id": "t3" } }
            ]
        })
        .to_string(),
    )
    .expect("write run1 geojson");

    let run1_result = serde_json::json!({
        "execution_id": "exec_run1",
        "metrics": { "tree_count": 3 },
        "artifacts": {
            "tree_points": {
                "file_path": geojson_run1.to_string_lossy(),
                "format": "application/geo+json"
            }
        }
    });

    let first_layers = publish_plugin_run_with_target(
        None,
        &env.result_store,
        &map_target,
        &run1_result,
        Some("Tree Detection · Sesi 1 · IMG_01.JPG".to_string()),
        Some(&image_id),
        None,
        Some(&session_id),
        Some(plugin_id),
        None,
        None,
        None,
    )
    .expect("first publish succeeds");
    assert_eq!(first_layers.len(), 1);
    let layer_id = first_layers[0].layer_id.clone();

    let loaded1 = {
        let mut orm_conn = orm_db.lock().expect("orm lock");
        get_saved_spatial_result(&mut orm_conn, &layer_id).expect("layer present after run 1")
    };
    assert_eq!(loaded1.spatial_results.len(), 3);

    // Run 2 with stricter threshold: only 1 feature with a different ID
    let geojson_run2 = artifact_dir.path().join("run2.geojson");
    std::fs::write(
        &geojson_run2,
        serde_json::json!({
            "type": "FeatureCollection",
            "features": [
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [106.809, -6.209] }, "properties": { "tree_id": "t_only" } }
            ]
        })
        .to_string(),
    )
    .expect("write run2 geojson");

    let run2_result = serde_json::json!({
        "execution_id": "exec_run2",
        "metrics": { "tree_count": 1 },
        "artifacts": {
            "tree_points": {
                "file_path": geojson_run2.to_string_lossy(),
                "format": "application/geo+json"
            }
        }
    });

    let second_layers = publish_plugin_run_with_target(
        None,
        &env.result_store,
        &map_target,
        &run2_result,
        Some("Tree Detection · Sesi 1 · IMG_01.JPG".to_string()),
        Some(&image_id),
        None,
        Some(&session_id),
        Some(plugin_id),
        None,
        None,
        None,
    )
    .expect("second publish succeeds");
    assert_eq!(second_layers.len(), 1);
    assert_eq!(second_layers[0].layer_id, layer_id);

    let loaded2 = {
        let mut orm_conn = orm_db.lock().expect("orm lock");
        get_saved_spatial_result(&mut orm_conn, &layer_id).expect("layer present after run 2")
    };
    assert_eq!(
        loaded2.spatial_results.len(),
        1,
        "stale feature rows from run 1 must be pruned when overwriting a deterministic layer"
    );
}

#[tokio::test]
async fn e2e_concurrent_bulk_toggle_and_healthcheck_do_not_lose_state_updates() {
    use super::plugin_batch::set_plugins_status_impl;
    use crate::plugin_manager::lifecycle::load_plugin_state;
    use crate::plugin_manager::registry::check_plugin_health_internal;

    let mut env = test_env();
    let plugins_root = tempfile::tempdir().expect("plugins root");
    let state_path = plugins_root.path().join("plugin_state.yaml");
    env.state.state_path = Some(state_path.clone());

    let health_script = "import json, sys\nprint(json.dumps({'status': 'healthy'}))\n";
    let ids = vec![
        "hc-plugin-a".to_string(),
        "hc-plugin-b".to_string(),
        "hc-plugin-c".to_string(),
    ];

    {
        let mut reg = env.state.plugins.write().await;
        for id in &ids {
            reg.register(make_e2e_python_plugin(
                plugins_root.path(),
                id,
                id,
                true,
                health_script,
                serde_json::json!([]),
                serde_json::json!({}),
            ));
        }
    }

    // Seed initial state file so healthcheck persistence is active
    set_plugins_status_impl(&env.state, &ids, true)
        .await
        .expect("initial seed");

    // Fire healthchecks concurrently with bulk disable to exercise state_file_lock
    let (h1, h2, h3, bulk) = tokio::join!(
        check_plugin_health_internal("hc-plugin-a", &env.state),
        check_plugin_health_internal("hc-plugin-b", &env.state),
        check_plugin_health_internal("hc-plugin-c", &env.state),
        set_plugins_status_impl(&env.state, &ids, false),
    );
    assert_eq!(h1.expect("h1").status, "healthy");
    assert_eq!(h2.expect("h2").status, "healthy");
    assert_eq!(h3.expect("h3").status, "healthy");
    assert!(bulk.expect("bulk disable").iter().all(|s| !s.enabled));

    let persisted = load_plugin_state(&state_path).expect("state yaml readable");
    for id in &ids {
        let record = persisted.plugins.get(id).expect("plugin record present");
        assert!(
            !record.enabled,
            "bulk disable must not be clobbered by concurrent healthcheck write for {id}"
        );
        assert_eq!(
            record
                .last_healthcheck
                .as_ref()
                .map(|hc| hc.status.as_str()),
            Some("healthy"),
            "healthcheck status must not be clobbered by concurrent bulk toggle for {id}"
        );
    }
}

#[tokio::test]
async fn e2e_plugin_batch_all_failing_reports_failed_and_rejects_duplicate_paired_scope() {
    use crate::commands::publish::MapPersistTarget;
    use crate::modules::module_03::tests::test_db::open_in_memory_orm_db;
    use crate::plugin_manager::batch::{
        prepare_plugin_batch, run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "PAIR_01.JPG", 11);
    write_dng(env.source_dir.path(), "PAIR_01.DNG", 4000, 3000);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let (jpg_id, dng_id) = {
        let conn = env.state.db.lock().expect("db lock");
        let imgs = flight_session::get_images_by_session(&conn, session_id).expect("imgs");
        let jpg = imgs
            .iter()
            .find(|img| img.format.as_deref() == Some("jpeg"))
            .expect("jpg")
            .id;
        let dng = imgs
            .iter()
            .find(|img| img.format.as_deref() == Some("dng"))
            .expect("dng")
            .id;
        (jpg, dng)
    };

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let fail_script = "import sys\nsys.stderr.write('boom\\n')\nsys.exit(1)\n";
    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "always-fail",
            "Always Fail",
            true,
            fail_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
    }

    let map_dir = tempfile::tempdir().expect("map storage");
    let map_target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::new(Mutex::new(open_in_memory_orm_db())),
    };
    let tasks = BackgroundTasks::default();

    // 1. All-failing batch must resolve to TaskState::Failed
    let failed_snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect("batch finishes with Failed snapshot");
    assert_eq!(failed_snapshot.state, TaskState::Failed);
    assert_eq!(failed_snapshot.done, 1);
    assert_eq!(failed_snapshot.unscorable, 1);
    assert!(failed_snapshot.error.is_some());

    // 2. Paired JPG and DNG must share the same resolved scope_key (`image:<jpg_id>`)
    //    so a live batch on the JPEG rejects a concurrent batch on its paired DNG.
    let jpg_plan = prepare_plugin_batch(
        &env.state,
        &env.result_store,
        &env.store,
        &StartPluginBatchRequest {
            scope: BatchTargetScope::Image { image_id: jpg_id },
            plugin_ids: None,
        },
    )
    .await
    .expect("jpg plan");
    let dng_plan = prepare_plugin_batch(
        &env.state,
        &env.result_store,
        &env.store,
        &StartPluginBatchRequest {
            scope: BatchTargetScope::Image { image_id: dng_id },
            plugin_ids: None,
        },
    )
    .await
    .expect("dng plan");
    assert_eq!(jpg_plan.scope_key, dng_plan.scope_key);
    assert_eq!(jpg_plan.scope_key, format!("image:{jpg_id}"));

    let live = tasks
        .try_start(
            crate::models::background_task::TaskKind::PluginBatch,
            &jpg_plan.title,
            &jpg_plan.scope_key,
            &jpg_plan.scope_label,
            jpg_plan.items.len(),
            0,
        )
        .expect("live task registered");

    let dup_err = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Image { image_id: dng_id },
            plugin_ids: None,
        },
        |_| {},
    )
    .await
    .expect_err("paired DNG must be rejected while its JPEG sibling has a live batch");
    assert_eq!(dup_err.code, "BATCH_ALREADY_RUNNING");

    tasks.finish(&live.snapshot.id, TaskState::Done, None);
}

fn with_consumes(
    mut bundle: crate::plugin_manager::models::PluginBundle,
    consumes: Vec<crate::plugin_manager::models::PluginArtifactConsumption>,
) -> crate::plugin_manager::models::PluginBundle {
    bundle.manifest.consumes = consumes;
    bundle
}

fn m4_consume_rule(producer_id: &str) -> crate::plugin_manager::models::PluginArtifactConsumption {
    let mut set_params = std::collections::BTreeMap::new();
    set_params.insert("mask_source".to_string(), serde_json::json!("file"));
    crate::plugin_manager::models::PluginArtifactConsumption {
        from_plugin: producer_id.to_string(),
        artifact: "vegetation_mask".to_string(),
        path_param: "mask_path".to_string(),
        set_params,
        format_prefix: Some("image/".to_string()),
    }
}

fn seeded_map_target(
    env: &TestEnv,
    session_id: Uuid,
) -> (
    tempfile::TempDir,
    crate::commands::publish::MapPersistTarget,
) {
    use crate::commands::publish::MapPersistTarget;
    use crate::modules::module_03::tests::test_db::{
        open_in_memory_orm_db, seed_project_and_sessions,
    };

    let map_dir = tempfile::tempdir().expect("map storage");
    let project_id = env_session_project(env, session_id);
    let mut orm_conn = open_in_memory_orm_db();
    seed_project_and_sessions(
        &mut orm_conn,
        &project_id,
        &[(&session_id.to_string(), "E2E session")],
    );
    let target = MapPersistTarget::Custom {
        storage_dir: map_dir.path().to_path_buf(),
        orm_db: Arc::new(Mutex::new(orm_conn)),
    };
    (map_dir, target)
}

#[tokio::test]
async fn e2e_batch_chains_upstream_artifact_overriding_saved_auto_config() {
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "CHAIN_01.JPG", 15);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let image_id = {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_images_by_session(&conn, session_id).expect("imgs")[0].id
    };

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let m4_script = r#"
import base64, pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
exec_id = re.search(r"^execution_id:\s*(\S+)", in_path.read_text(), re.MULTILINE).group(1)
mask_path = out_path.parent / "m4_vegetation_mask.png"
mask_path.write_bytes(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 5\n"
    "metrics:\n"
    "  vegetation_percentage: 55.0\n"
    "artifacts:\n"
    "  vegetation_mask:\n"
    f"    file_path: \"{mask_path.as_posix()}\"\n"
    "    format: \"image/png\"\n"
    "    bounds: [106.8, -6.2, 106.81, -6.19]\n"
    "error: null\n"
)
"#;

    let m5_script = r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
src_m = re.search(r"^\s*mask_source:\s*['\"]?([^'\"\r\n]+)['\"]?", text, re.MULTILINE)
path_m = re.search(r"^\s*mask_path:\s*['\"]?([^'\"\r\n]+)['\"]?", text, re.MULTILINE)
assert src_m and src_m.group(1).strip() == "file", f"expected mask_source=file in:\n{text}"
assert path_m, f"expected mask_path in:\n{text}"
mask_file = pathlib.Path(path_m.group(1).strip())
assert mask_file.is_file(), f"chained mask_path missing on disk: {mask_file}"
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  coverage_percentage: 61.2\n"
    "artifacts: {}\n"
    "error: null\n"
)
"#;

    let m5_params = serde_json::json!([
        { "name": "mask_source", "type": "select", "options": ["auto", "file"], "default": "auto" },
        { "name": "mask_path", "type": "string", "default": "" }
    ]);

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "m4-stub",
            "M4 Stub",
            true,
            m4_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        // Simulate user having saved `mask_source: "auto"` in PluginConfigModal.
        reg.register(with_consumes(
            make_e2e_python_plugin(
                plugins_root.path(),
                "m5-stub",
                "M5 Stub",
                true,
                m5_script,
                m5_params,
                serde_json::json!({ "mask_source": "auto" }),
            ),
            vec![m4_consume_rule("m4-stub")],
        ));
    }

    let (_map_dir, map_target) = seeded_map_target(&env, session_id);
    let tasks = BackgroundTasks::default();

    let snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: Some(vec!["m4-stub".to_string(), "m5-stub".to_string()]),
        },
        |_| {},
    )
    .await
    .expect("chained batch run");

    assert_eq!(snapshot.state, TaskState::Done);
    assert_eq!(snapshot.done, 2);
    assert_eq!(snapshot.unscorable, 0);

    let stored = env
        .result_store
        .latest_for_image(&image_id.to_string())
        .expect("results");
    assert_eq!(stored.len(), 2);
    let m5_row = stored
        .iter()
        .find(|row| row.plugin_id == "m5-stub")
        .expect("m5 result");
    assert_eq!(m5_row.metrics["coverage_percentage"], 61.2);
}

#[tokio::test]
async fn e2e_batch_chains_artifact_on_non_geotagged_image_no_map_output() {
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "NOGPS_01.JPG", 22);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let plugins_root = tempfile::tempdir().expect("plugins root");
    // No bounds => publish_batch_item returns NO_MAP_OUTPUT, must still retain artifact for downstream.
    let m4_no_gps_script = r#"
import base64, pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
exec_id = re.search(r"^execution_id:\s*(\S+)", in_path.read_text(), re.MULTILINE).group(1)
mask_path = out_path.parent / "mask_nogps.png"
mask_path.write_bytes(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  vegetation_percentage: 42.0\n"
    "artifacts:\n"
    "  vegetation_mask:\n"
    f"    file_path: \"{mask_path.as_posix()}\"\n"
    "    format: \"image/png\"\n"
    "error: null\n"
)
"#;
    let m5_script = r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
path_m = re.search(r"^\s*mask_path:\s*['\"]?([^'\"\r\n]+)['\"]?", text, re.MULTILINE)
assert path_m and pathlib.Path(path_m.group(1).strip()).is_file()
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  coverage_percentage: 42.0\n"
    "artifacts: {}\n"
    "error: null\n"
)
"#;

    let m5_params = serde_json::json!([
        { "name": "mask_source", "type": "select", "options": ["auto", "file"], "default": "auto" },
        { "name": "mask_path", "type": "string", "default": "" }
    ]);

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "m4-stub",
            "M4 Stub",
            true,
            m4_no_gps_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(with_consumes(
            make_e2e_python_plugin(
                plugins_root.path(),
                "m5-stub",
                "M5 Stub",
                true,
                m5_script,
                m5_params,
                serde_json::json!({}),
            ),
            vec![m4_consume_rule("m4-stub")],
        ));
    }

    let (_map_dir, map_target) = seeded_map_target(&env, session_id);
    let tasks = BackgroundTasks::default();

    let snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: Some(vec!["m4-stub".to_string(), "m5-stub".to_string()]),
        },
        |_| {},
    )
    .await
    .expect("batch succeeds despite NO_MAP_OUTPUT");

    assert_eq!(snapshot.state, TaskState::Done);
    assert_eq!(snapshot.done, 2);
}

#[tokio::test]
async fn e2e_batch_consumer_alone_uses_stored_artifact_and_rejects_deleted_mask() {
    use super::plugin_batch::inspect_plugin_batch_impl;
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };
    use crate::plugin_manager::batch_dependencies::BatchDependencyIssueKind;

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    write_jpeg(env.source_dir.path(), "STORED_01.JPG", 31);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let image_id = {
        let conn = env.state.db.lock().expect("db lock");
        flight_session::get_images_by_session(&conn, session_id).expect("imgs")[0].id
    };

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let m4_script = r#"
import base64, pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
exec_id = re.search(r"^execution_id:\s*(\S+)", in_path.read_text(), re.MULTILINE).group(1)
mask_path = out_path.parent / "stored_mask.png"
mask_path.write_bytes(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  vegetation_percentage: 50.0\n"
    "artifacts:\n"
    "  vegetation_mask:\n"
    f"    file_path: \"{mask_path.as_posix()}\"\n"
    "    format: \"image/png\"\n"
    "error: null\n"
)
"#;
    let m5_script = r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
path_m = re.search(r"^\s*mask_path:\s*['\"]?([^'\"\r\n]+)['\"]?", text, re.MULTILINE)
assert path_m and pathlib.Path(path_m.group(1).strip()).is_file()
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  coverage_percentage: 77.7\n"
    "artifacts: {}\n"
    "error: null\n"
)
"#;
    let m5_params = serde_json::json!([
        { "name": "mask_source", "type": "select", "options": ["auto", "file"], "default": "auto" },
        { "name": "mask_path", "type": "string", "default": "" }
    ]);

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "m4-stub",
            "M4 Stub",
            true,
            m4_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(with_consumes(
            make_e2e_python_plugin(
                plugins_root.path(),
                "m5-stub",
                "M5 Stub",
                true,
                m5_script,
                m5_params,
                serde_json::json!({}),
            ),
            vec![m4_consume_rule("m4-stub")],
        ));
    }

    let (_map_dir, map_target) = seeded_map_target(&env, session_id);
    let tasks = BackgroundTasks::default();

    // First run M4 alone to store its vegetation_mask in plugin_image_result.
    run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: Some(vec!["m4-stub".to_string()]),
        },
        |_| {},
    )
    .await
    .expect("m4 run");

    let m5_req = StartPluginBatchRequest {
        scope: BatchTargetScope::Session { session_id },
        plugin_ids: Some(vec!["m5-stub".to_string()]),
    };

    let report_ok =
        inspect_plugin_batch_impl(&env.state, &env.result_store, &env.store, m5_req.clone())
            .await
            .expect("preflight");
    assert!(report_ok.ready);
    assert_eq!(report_ok.stored_ready.len(), 1);
    assert_eq!(report_ok.stored_ready[0].ready_image_count, 1);

    let m5_snap = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        m5_req.clone(),
        |_| {},
    )
    .await
    .expect("m5 standalone using stored mask");
    assert_eq!(m5_snap.state, TaskState::Done);

    // Delete the mask PNG on disk -> preflight & batch run must detect missing file and block.
    let mask_file = env
        .result_store
        .latest_artifact_for_plugin(
            &image_id.to_string(),
            "m4-stub",
            "vegetation_mask",
            Some("image/"),
        )
        .expect("lookup")
        .expect("stored mask path");
    std::fs::remove_file(&mask_file).expect("delete stored mask");

    let report_missing =
        inspect_plugin_batch_impl(&env.state, &env.result_store, &env.store, m5_req.clone())
            .await
            .expect("preflight missing");
    assert!(!report_missing.ready);
    assert_eq!(
        report_missing.issues[0].kind,
        BatchDependencyIssueKind::MissingUpstreamArtifact
    );

    let err = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        m5_req,
        |_| {},
    )
    .await
    .expect_err("deleted stored mask must fail preflight");
    assert_eq!(err.code, "MISSING_UPSTREAM_ARTIFACT");
}

#[tokio::test]
async fn e2e_batch_rejects_wrong_order_and_blocks_downstream_on_upstream_failure() {
    use crate::plugin_manager::batch::{
        run_plugin_batch_impl, BatchTargetScope, StartPluginBatchRequest,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");

    let session_id = env_session(&env);
    let img1_src = write_jpeg(env.source_dir.path(), "FAIL_IMG1.JPG", 41);
    let _ = img1_src;
    write_jpeg(env.source_dir.path(), "PASS_IMG2.JPG", 42);
    import_images_impl(
        &env.state,
        &env.store,
        session_id,
        &sources(&[env.source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    let (img1_id, _img2_id) = {
        let conn = env.state.db.lock().expect("db lock");
        let imgs = flight_session::get_images_by_session(&conn, session_id).expect("imgs");
        let i1 = imgs
            .iter()
            .find(|img| img.file_path.contains("FAIL_IMG1"))
            .expect("img1")
            .id;
        let i2 = imgs
            .iter()
            .find(|img| img.file_path.contains("PASS_IMG2"))
            .expect("img2")
            .id;
        (i1, i2)
    };

    // Plant an older stored M4 mask on img1 on disk; when M4 fails mid-batch on img1, M5 must
    // still be blocked rather than silently falling back to this stale mask.
    let stale_dir = tempfile::tempdir().expect("stale mask dir");
    let stale_mask = stale_dir.path().join("stale_mask.png");
    std::fs::write(&stale_mask, b"not_actually_used").expect("write stale mask");
    env.result_store
        .upsert_result(
            &img1_id.to_string(),
            Some(&session_id.to_string()),
            "m4-stub",
            Some("exec-old"),
            &serde_json::json!({}),
            &serde_json::json!({
                "vegetation_mask": {
                    "file_path": stale_mask.display().to_string(),
                    "format": "image/png"
                }
            }),
        )
        .expect("seed stale result");

    let spawn_log = tempfile::tempdir().expect("spawn log");
    let m5_spawn_file = spawn_log.path().join("m5_images.txt");

    let plugins_root = tempfile::tempdir().expect("plugins root");
    let m4_conditional_script = r#"
import base64, pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
if "FAIL_IMG1" in text:
    sys.stderr.write("synthetic m4 failure\n")
    sys.exit(1)
mask_path = out_path.parent / "fresh_img2.png"
mask_path.write_bytes(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
))
out_path.write_text(
    f"execution_id: {exec_id}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  vegetation_percentage: 60.0\n"
    "artifacts:\n"
    "  vegetation_mask:\n"
    f"    file_path: \"{mask_path.as_posix()}\"\n"
    "    format: \"image/png\"\n"
    "error: null\n"
)
"#;
    let m5_script = format!(
        r#"
import pathlib, re, sys
in_path = pathlib.Path(sys.argv[sys.argv.index("--input") + 1])
out_path = pathlib.Path(sys.argv[sys.argv.index("--output") + 1])
text = in_path.read_text()
exec_id = re.search(r"^execution_id:\s*(\S+)", text, re.MULTILINE).group(1)
with open(r"{}", "a", encoding="utf-8") as logf:
    logf.write(text + "\n---\n")
out_path.write_text(
    f"execution_id: {{exec_id}}\n"
    "status: success\n"
    "execution_time_ms: 4\n"
    "metrics:\n"
    "  coverage_percentage: 60.0\n"
    "artifacts: {{}}\n"
    "error: null\n"
)
"#,
        m5_spawn_file.display()
    );
    let m5_params = serde_json::json!([
        { "name": "mask_source", "type": "select", "options": ["auto", "file"], "default": "auto" },
        { "name": "mask_path", "type": "string", "default": "" }
    ]);

    {
        let mut reg = env.state.plugins.write().await;
        reg.register(make_e2e_python_plugin(
            plugins_root.path(),
            "m4-stub",
            "M4 Stub",
            true,
            m4_conditional_script,
            serde_json::json!([]),
            serde_json::json!({}),
        ));
        reg.register(with_consumes(
            make_e2e_python_plugin(
                plugins_root.path(),
                "m5-stub",
                "M5 Stub",
                true,
                &m5_script,
                m5_params,
                serde_json::json!({}),
            ),
            vec![m4_consume_rule("m4-stub")],
        ));
    }

    let (_map_dir, map_target) = seeded_map_target(&env, session_id);
    let tasks = BackgroundTasks::default();

    // 1. Reversed order [m5, m4] must be rejected up front with DEPENDENCY_ORDER_INVALID.
    let order_err = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target.clone(),
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: Some(vec!["m5-stub".to_string(), "m4-stub".to_string()]),
        },
        |_| {},
    )
    .await
    .expect_err("wrong dependency order must be rejected");
    assert_eq!(order_err.code, "DEPENDENCY_ORDER_INVALID");

    // 2. Proper order [m4, m5]: img1 fails m4 -> m5 blocked on img1; img2 succeeds both.
    let snapshot = run_plugin_batch_impl(
        None,
        &env.state,
        &env.result_store,
        &env.store,
        &tasks,
        map_target,
        StartPluginBatchRequest {
            scope: BatchTargetScope::Session { session_id },
            plugin_ids: Some(vec!["m4-stub".to_string(), "m5-stub".to_string()]),
        },
        |_| {},
    )
    .await
    .expect("batch finishes with partial failure");

    assert_eq!(snapshot.state, TaskState::Warn);
    assert_eq!(snapshot.done, 4);
    assert_eq!(snapshot.unscorable, 2);

    let spawned_text = std::fs::read_to_string(&m5_spawn_file).expect("m5 log exists");
    assert!(
        !spawned_text.contains("FAIL_IMG1"),
        "m5-stub must not be spawned on FAIL_IMG1 when m4-stub failed:\n{spawned_text}"
    );
    assert!(
        spawned_text.contains("PASS_IMG2"),
        "m5-stub must run on PASS_IMG2:\n{spawned_text}"
    );
}

#[test]
fn e2e_job_retention_never_and_env_override_save() {
    use crate::commands::plugins::{get_job_retention_policy_impl, set_job_retention_policy_impl};
    use crate::plugin_manager::executor::{
        sweep_startup_job_dirs, RetentionConfigStatus, RetentionPolicy, RetentionSource,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");
    let config_path = env._root.path().join("run_retention.yaml");
    let runs_root = env._root.path().join("plugin_runs");
    let orphan_dir = runs_root.join("exec_20261201_orphan_1");
    std::fs::create_dir_all(&orphan_dir).expect("orphan dir");
    std::fs::write(orphan_dir.join("out.png"), b"png").expect("orphan file");

    let saved = set_job_retention_policy_impl(Some(&config_path), None, RetentionPolicy::Never)
        .expect("save never policy");
    assert_eq!(saved.policy, Some(RetentionPolicy::Never));
    assert_eq!(saved.source, RetentionSource::Saved);
    assert_eq!(saved.config_status, RetentionConfigStatus::Ok);

    let loaded = get_job_retention_policy_impl(Some(&config_path), None);
    assert_eq!(loaded, saved);
    assert_eq!(
        sweep_startup_job_dirs(&env.result_store, &[runs_root], Some(&config_path), None),
        0
    );
    assert!(
        orphan_dir.exists(),
        "Never policy must keep unreferenced runs"
    );

    // Corrupt config while env override is active: saving still succeeds, writes the file,
    // recovers config_status to Ok, and reports source == Env with env_days == Some(5).
    std::fs::write(&config_path, "corrupt: [yaml").expect("corrupt config");
    let recovered =
        set_job_retention_policy_impl(Some(&config_path), Some("5"), RetentionPolicy::Days30)
            .expect("save while env active");
    assert_eq!(recovered.policy, Some(RetentionPolicy::Days30));
    assert_eq!(recovered.env_days, Some(5));
    assert_eq!(recovered.source, RetentionSource::Env);
    assert_eq!(recovered.config_status, RetentionConfigStatus::Ok);

    let after_env_removed = get_job_retention_policy_impl(Some(&config_path), None);
    assert_eq!(after_env_removed.policy, Some(RetentionPolicy::Days30));
    assert_eq!(after_env_removed.source, RetentionSource::Saved);
    assert_eq!(after_env_removed.config_status, RetentionConfigStatus::Ok);
}

#[tokio::test]
async fn e2e_manual_cleanup_protects_db_and_tracker_jobs() {
    use crate::commands::plugins::{
        cleanup_unreferenced_plugin_runs_impl, preview_unreferenced_plugin_runs_impl,
    };
    use crate::plugin_manager::executor::{JobRecord, JobStatusDto};

    let env = test_env();
    env.result_store.migrate().expect("result schema");
    let runs_root = env._root.path().join("plugin_runs");

    let db_dir = runs_root.join("exec_20261201_db_1");
    let running_dir = runs_root.join("exec_20261202_running_2");
    let completed_dir = runs_root.join("exec_20261203_done_3");
    let orphan_dir = runs_root.join("exec_20261204_orphan_4");

    for dir in [&db_dir, &running_dir, &completed_dir, &orphan_dir] {
        std::fs::create_dir_all(dir).expect("create run dir");
    }
    std::fs::write(db_dir.join("mask.png"), b"12345").expect("db file");
    std::fs::write(running_dir.join("payload.yaml"), b"123456").expect("running file");
    std::fs::write(completed_dir.join("result.yaml"), b"1234567").expect("completed file");
    std::fs::write(orphan_dir.join("mask.png"), b"12345678").expect("orphan file");

    env.result_store
        .upsert_result(
            "img-1",
            None,
            "plugin-a",
            Some("exec_20261201_db"),
            &serde_json::json!({}),
            &serde_json::json!({
                "mask": {
                    "file_path": db_dir.join("mask.png").display().to_string(),
                    "format": "image/png"
                }
            }),
        )
        .expect("seed db result");

    {
        let mut tracker = env.state.jobs.write().await;
        tracker.jobs.insert(
            "exec_20261202_running".to_string(),
            JobRecord {
                job_id: "exec_20261202_running".to_string(),
                plugin_id: "plugin-a".to_string(),
                status: JobStatusDto::Running {
                    progress_pct: 50,
                    stage: "processing".to_string(),
                },
                result: None,
                started_at: "2026-12-02T00:00:00Z".to_string(),
                abort_handle: None,
                child_pid: None,
                output_dir: Some(running_dir.clone()),
            },
        );
        tracker.jobs.insert(
            "exec_20261203_done".to_string(),
            JobRecord {
                job_id: "exec_20261203_done".to_string(),
                plugin_id: "plugin-a".to_string(),
                status: JobStatusDto::Completed {
                    execution_time_ms: 42,
                },
                result: None,
                started_at: "2026-12-03T00:00:00Z".to_string(),
                abort_handle: None,
                child_pid: None,
                output_dir: Some(completed_dir.clone()),
            },
        );
    }

    let roots = vec![runs_root];
    let preview = preview_unreferenced_plugin_runs_impl(
        &env.state,
        &env.result_store,
        &roots,
        Duration::ZERO,
    )
    .await
    .expect("preview");
    assert_eq!(preview.candidate_count, 1);
    assert_eq!(preview.total_bytes, 8);

    let report = cleanup_unreferenced_plugin_runs_impl(
        &env.state,
        &env.result_store,
        &roots,
        Duration::ZERO,
    )
    .await
    .expect("cleanup");
    assert_eq!(report.removed_count, 1);
    assert_eq!(report.freed_bytes, 8);
    assert_eq!(report.failed_count, 0);

    assert!(db_dir.exists());
    assert!(running_dir.exists());
    assert!(completed_dir.exists());
    assert!(!orphan_dir.exists());
}

#[tokio::test]
async fn e2e_manual_cleanup_respects_min_age() {
    use crate::commands::plugins::{
        cleanup_unreferenced_plugin_runs_impl, preview_unreferenced_plugin_runs_impl,
    };

    let env = test_env();
    env.result_store.migrate().expect("result schema");
    let runs_root = env._root.path().join("plugin_runs");
    let fresh_dir = runs_root.join("exec_20261214_fresh_1");
    std::fs::create_dir_all(&fresh_dir).expect("fresh dir");
    std::fs::write(fresh_dir.join("out.png"), b"1234").expect("fresh file");

    let roots = vec![runs_root];
    let min_age = Duration::from_secs(3600);

    let preview =
        preview_unreferenced_plugin_runs_impl(&env.state, &env.result_store, &roots, min_age)
            .await
            .expect("preview");
    assert_eq!(preview.candidate_count, 0);
    assert_eq!(preview.total_bytes, 0);

    let report =
        cleanup_unreferenced_plugin_runs_impl(&env.state, &env.result_store, &roots, min_age)
            .await
            .expect("cleanup");
    assert_eq!(report.removed_count, 0);
    assert_eq!(report.freed_bytes, 0);
    assert_eq!(report.failed_count, 0);
    assert!(fresh_dir.exists());
}
