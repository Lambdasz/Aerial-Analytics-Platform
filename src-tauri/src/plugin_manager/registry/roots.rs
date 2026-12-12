//! Where plugins live: a read-only built-in folder and the user's own folder.
//!
//! A debug build reads the repository's `plugins/` folder as built-in, so
//! `npm run tauri dev` runs the plugins being worked on. Release builds ship
//! without plugins (users install plugin zips), but an installed app still
//! reads `<resources>/plugins` if a build ever bundles one. Either may be
//! read-only, so nothing is ever written there.
//!
//! Plugins installed from a `.zip` and `plugin_state.yaml` live in the user
//! folder, `<app-data-dir>/plugins`, which is always writable.
//!
//! The planning here is pure; [`init_builtin_plugins_dir`] and
//! [`builtin_plugins_dir`] hold the decided built-in folder for later
//! rescans, like `executor::init_job_root` does for run folders.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::super::models::{PluginBundle, PluginSource, PluginStateRecord, PluginStateStore};

/// File name of the persisted plugin state, kept in the user folder.
pub const STATE_FILE: &str = "plugin_state.yaml";

/// The two folders plugins are read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRoots {
    /// Read-only folder of plugins shipped with the app, when one was found.
    pub builtin: Option<PathBuf>,
    /// Writable folder for `.zip` installs and `plugin_state.yaml`.
    pub user: PathBuf,
}

impl PluginRoots {
    /// Path of `plugin_state.yaml` in the user folder.
    pub fn state_file(&self) -> PathBuf {
        self.user.join(STATE_FILE)
    }
}

/// Candidate folders for [`plan_plugin_roots`], gathered by the caller.
#[derive(Debug, Clone)]
pub struct RootCandidates {
    /// The repository's `plugins/` folder, only offered by debug builds.
    pub dev_repo: Option<PathBuf>,
    /// `<resources>/plugins` of the running app, when Tauri reports one.
    pub resource: Option<PathBuf>,
    /// Working-directory-relative folders the app used before plugins were
    /// bundled (`plugins`, `../plugins`, …), tried last.
    pub legacy: Vec<PathBuf>,
    /// The writable user folder, `<app-data-dir>/plugins`.
    pub user: PathBuf,
}

/// Picks the built-in folder: the repository in a debug build, otherwise
/// the app's resource folder, otherwise the first legacy folder that exists.
///
/// # Purity
/// Pure given `is_dir`, which the caller backs with the filesystem.
pub fn plan_plugin_roots(
    candidates: &RootCandidates,
    is_dir: impl Fn(&Path) -> bool,
) -> PluginRoots {
    let builtin = candidates
        .dev_repo
        .iter()
        .chain(candidates.resource.iter())
        .chain(candidates.legacy.iter())
        .find(|dir| is_dir(dir))
        .cloned();
    PluginRoots {
        builtin,
        user: candidates.user.clone(),
    }
}

/// The `plugin_state.yaml` to copy into the user folder on first start,
/// when the user folder has none yet and the built-in folder has one.
///
/// Before plugins were bundled the state file lived next to the built-in
/// plugins (`plugins/plugin_state.yaml` in a checkout), so copying it keeps a
/// developer's enabled flags and saved parameters. The old file is left alone.
///
/// # Purity
/// Pure given `is_file`.
pub fn plan_state_migration(
    roots: &PluginRoots,
    is_file: impl Fn(&Path) -> bool,
) -> Option<(PathBuf, PathBuf)> {
    let target = roots.state_file();
    let source = roots.builtin.as_ref()?.join(STATE_FILE);
    (source != target && !is_file(&target) && is_file(&source)).then_some((source, target))
}

/// Joins built-in and user bundles into one list.
///
/// With `separate` roots every user bundle is marked `"user"`, so it can be
/// removed even when `plugin_state.yaml` was lost, and a user bundle whose id
/// a built-in plugin already uses is skipped with a warning: built-in plugins
/// cannot be replaced. Without separate roots (both lists come from the same
/// folder) the user list is expected to be empty.
///
/// # Purity
/// Pure deterministic merge; returns the warnings instead of printing them.
pub fn merge_root_bundles(
    builtin: Vec<PluginBundle>,
    user: Vec<PluginBundle>,
    separate: bool,
) -> (Vec<PluginBundle>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut merged = builtin;
    for mut bundle in user {
        let id = &bundle.manifest.metadata.id;
        if merged.iter().any(|b| &b.manifest.metadata.id == id) {
            warnings.push(format!(
                "Warning: skipping installed plugin '{id}' at {:?}: a built-in plugin uses that id",
                bundle.install_path
            ));
            continue;
        }
        if separate {
            bundle.source = "user".to_string();
        }
        merged.push(bundle);
    }
    (merged, warnings)
}

/// Marks as `user` every `builtin` record of `plugin_state.yaml` whose id no
/// built-in plugin uses any more; `None` when there is none.
///
/// A record keeps the source the plugin had when it was written. Plugins
/// that came with an older version of the app, or from the repository in a
/// debug build, stay `builtin` after the app stops shipping them. Install and
/// removal both refuse a `builtin` id, so such a record would block the
/// plugin's `.zip` for good. Only the built-in folder decides what is built in.
///
/// # Purity
/// Pure deterministic projection; clones the store only when a record changes.
pub fn release_stale_builtin_records(
    store: &PluginStateStore,
    builtin_ids: &HashSet<&str>,
) -> Option<PluginStateStore> {
    let is_stale = |id: &str, record: &PluginStateRecord| {
        record.source == PluginSource::Builtin && !builtin_ids.contains(id)
    };
    if !store
        .plugins
        .iter()
        .any(|(id, record)| is_stale(id, record))
    {
        return None;
    }
    let mut next = store.clone();
    for (id, record) in next.plugins.iter_mut() {
        if is_stale(id, record) {
            record.source = PluginSource::User;
        }
    }
    Some(next)
}

static BUILTIN_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Records the built-in folder decided at startup; later calls are ignored.
pub fn init_builtin_plugins_dir(dir: Option<PathBuf>) {
    let _ = BUILTIN_DIR.set(dir);
}

/// The built-in folder recorded by [`init_builtin_plugins_dir`], if any.
pub fn builtin_plugins_dir() -> Option<&'static Path> {
    BUILTIN_DIR.get().and_then(|dir| dir.as_deref())
}
