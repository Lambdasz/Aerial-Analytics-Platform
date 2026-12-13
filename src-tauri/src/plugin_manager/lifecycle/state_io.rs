//! # Domain 2 (Imperative Shell): State Persistence & Job/Path Helpers
//!
//! Handles `plugin_state.yaml` loading/atomic saving, blocking-pool dispatch,
//! default state path resolution, and active-job checks.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::JobStatusDto;
use crate::plugin_manager::models::{PluginSource, PluginStateStore};
use crate::plugin_manager::registry::PluginRegistry;

use super::state_planner::with_applied_state;

/// Process-wide mutex serializing `plugin_state.yaml` read-modify-write cycles so
/// concurrent writers (e.g. startup healthcheck sweep + bulk Enable/Disable All +
/// config updates) never overwrite each other's updates with a stale snapshot.
static STATE_FILE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Executes `f` while holding the `plugin_state.yaml` read-modify-write lock.
///
/// Recovers from a poisoned mutex since the guard protects only file serialization
/// order and holds no in-memory state. Never hold across `.await` or subprocess calls.
///
/// # Purity
/// Imperative shell: synchronizes blocking filesystem read-modify-write operations.
pub(crate) fn with_state_file_lock<T>(f: impl FnOnce() -> T) -> T {
    let lock = STATE_FILE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f()
}

/// Offloads synchronous filesystem/ZIP/persistence work onto Tokio's blocking pool.
///
/// # Purity
/// Imperative shell: dispatches an impure blocking closure via `tokio::task::spawn_blocking`.
pub(super) async fn run_blocking_io<T, F>(label: &str, f: F) -> Result<T, PluginError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, PluginError> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| PluginError::StateError(format!("{} task failed: {}", label, e)))?
}

/// Resolves the state path from optional config, loads `plugin_state.yaml`, applies `update_fn`,
/// and persists atomically on Tokio's blocking thread pool.
///
/// # Purity
/// Imperative shell: reads `Utc::now()` clock and dispatches state load/save on `spawn_blocking`.
pub(super) async fn persist_state_update_blocking<F>(
    label: &str,
    app_state: &crate::AppState,
    update_fn: F,
) -> Result<(), PluginError>
where
    F: FnOnce(&PluginStateStore, &str) -> PluginStateStore + Send + 'static,
{
    let configured_state_path = app_state.state_path.clone();
    let now_iso = chrono::Utc::now().to_rfc3339();
    run_blocking_io(label, move || {
        with_state_file_lock(|| {
            let state_path = resolve_state_path(configured_state_path);
            let store = load_plugin_state(&state_path).unwrap_or_default();
            let next_store = update_fn(&store, &now_iso);
            save_plugin_state(&state_path, &next_store)
        })
    })
    .await
}

/// Compatibility wrapper delegating to [`with_applied_state`].
///
/// # Purity
/// Impure in-place mutation facade over pure [`with_applied_state`].
pub(crate) fn apply_state_to_registry(registry: &mut PluginRegistry, store: &PluginStateStore) {
    *registry = with_applied_state(registry, store);
}

/// Fallback default path for `plugin_state.yaml` if none is specified in `AppState`.
///
/// # Purity
/// Impure filesystem probe (`Path::is_dir`) over candidate plugin directories.
pub(crate) fn default_state_path() -> PathBuf {
    let candidate_dirs = [
        PathBuf::from("plugins"),
        PathBuf::from("../plugins"),
        PathBuf::from("../../plugins"),
    ];

    candidate_dirs
        .iter()
        .find(|dir| dir.is_dir())
        .map(|dir| dir.join("plugin_state.yaml"))
        .unwrap_or_else(|| PathBuf::from("plugins").join("plugin_state.yaml"))
}

/// Resolves the configured `plugin_state.yaml` path or falls back to [`default_state_path`].
///
/// # Purity
/// Impure when `configured_state_path` is `None` (delegates to [`default_state_path`]).
pub(super) fn resolve_state_path(configured_state_path: Option<PathBuf>) -> PathBuf {
    configured_state_path.unwrap_or_else(default_state_path)
}

/// Derives the plugins root directory from a `plugin_state.yaml` path.
///
/// # Purity
/// Pure deterministic path projection over `&Path`.
pub(super) fn plugins_dir_from_state_path(state_path: &Path) -> PathBuf {
    match state_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("plugins"),
    }
}

/// Maps a bundle source label (`"user"` vs `"builtin"`) to [`PluginSource`].
///
/// # Purity
/// Pure deterministic mapping over `&str`; delegates to [`PluginSource::from_label`].
pub(super) fn plugin_source_from_label(source: &str) -> PluginSource {
    PluginSource::from_label(source)
}

/// Checks whether `plugin_id` currently has a queued or running job in `app_state.jobs`.
///
/// # Purity
/// Imperative shell: acquires async read lock on `app_state.jobs`.
pub(super) async fn is_plugin_job_active(app_state: &crate::AppState, plugin_id: &str) -> bool {
    let tracker = app_state.jobs.read().await;
    tracker.jobs.values().any(|job| {
        job.plugin_id == plugin_id
            && matches!(
                job.status,
                JobStatusDto::Queued | JobStatusDto::Running { .. }
            )
    })
}

/// Reads and parses `plugin_state.yaml` from disk.
///
/// Returns empty default store if the state file does not yet exist.
///
/// # Purity
/// Impure filesystem read and YAML deserialization helper.
pub(crate) fn load_plugin_state(state_path: &Path) -> Result<PluginStateStore, PluginError> {
    if !state_path.exists() {
        return Ok(PluginStateStore::default());
    }

    let raw = std::fs::read_to_string(state_path).map_err(|e| PluginError::Io(e.to_string()))?;
    let store: PluginStateStore = serde_yaml::from_str(&raw).map_err(|e| {
        PluginError::StateError(format!(
            "Failed to parse plugin state from {:?}: {}",
            state_path, e
        ))
    })?;

    Ok(store)
}

/// Atomically persists current plugin states to `plugin_state.yaml`.
///
/// Writes to a temporary file (`.tmp`) first, then performs an atomic rename.
///
/// # Purity
/// Impure filesystem write, `fsync`, UUID generation, and atomic rename helper.
pub(crate) fn save_plugin_state(
    state_path: &Path,
    state: &PluginStateStore,
) -> Result<(), PluginError> {
    use std::io::Write;
    let parent = state_path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| PluginError::Io(e.to_string()))?;

    let temp_file_path = state_path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
    let serialized =
        serde_yaml::to_string(state).map_err(|e| PluginError::Serialization(e.to_string()))?;

    let mut file =
        std::fs::File::create(&temp_file_path).map_err(|e| PluginError::Io(e.to_string()))?;
    file.write_all(serialized.as_bytes())
        .map_err(|e| PluginError::Io(e.to_string()))?;
    file.sync_all()
        .map_err(|e| PluginError::Io(e.to_string()))?;

    std::fs::rename(&temp_file_path, state_path).map_err(|e| PluginError::Io(e.to_string()))?;
    Ok(())
}
