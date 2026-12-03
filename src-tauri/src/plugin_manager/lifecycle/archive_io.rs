//! # Domain 2 (Imperative Shell): ZIP Archive Staging, Extraction & Commit
//!
//! Handles Zip-Slip/symlink-safe archive extraction, temporary staging,
//! atomic directory move/copy fallback, and installation commit with rollback.

use std::path::{Path, PathBuf};

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::PluginBundle;
use crate::plugin_manager::registry::{parse_and_validate_plugin_yaml, ValidatedPluginContract};

use super::install_validator::{
    assemble_user_plugin_bundle, resolve_staged_plugin_root, validate_installation_preconditions,
};
use super::state_io::{
    load_plugin_state, plugins_dir_from_state_path, resolve_state_path, save_plugin_state,
    with_state_file_lock,
};
use super::state_planner::with_install_update;

/// Staged archive extraction payload passed from staging to commit inside blocking workers.
pub(super) struct StagedPluginArchive {
    pub(super) temp_dir: tempfile::TempDir,
    pub(super) state_path: PathBuf,
    pub(super) plugins_dir: PathBuf,
    pub(super) plugin_source_dir: PathBuf,
    pub(super) contract: ValidatedPluginContract,
}

/// Extracts `archive_path` into a staging directory under `plugins_dir` and parses `plugin.yaml`.
///
/// # Purity
/// Impure synchronous ZIP and filesystem I/O (intended for `tokio::task::spawn_blocking`).
pub(super) fn stage_plugin_archive(
    archive_path: &Path,
    configured_state_path: Option<PathBuf>,
) -> Result<StagedPluginArchive, PluginError> {
    let file = std::fs::File::open(archive_path)
        .map_err(|e| PluginError::ArchiveError(format!("Cannot open archive file: {}", e)))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| PluginError::ArchiveError(format!("Invalid zip archive: {}", e)))?;

    let state_path = resolve_state_path(configured_state_path);
    let plugins_dir = plugins_dir_from_state_path(&state_path);
    std::fs::create_dir_all(&plugins_dir)
        .map_err(|e| PluginError::Io(format!("Cannot create plugins directory: {}", e)))?;

    // Extract into a temporary staging folder within plugins_dir (Zero disk remnants on failure)
    let temp_dir = tempfile::Builder::new()
        .prefix("staging_plugin_")
        .tempdir_in(&plugins_dir)
        .map_err(|e| PluginError::Io(format!("Cannot create staging directory: {}", e)))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| PluginError::ArchiveError(e.to_string()))?;
        verify_and_extract_entry(&mut entry, temp_dir.path())?;
    }

    let staging_path = temp_dir.path();
    let has_root_plugin_yaml = staging_path.join("plugin.yaml").is_file();
    let candidates = if has_root_plugin_yaml {
        Vec::new()
    } else {
        std::fs::read_dir(staging_path)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| p.is_dir() && p.join("plugin.yaml").is_file())
            .collect()
    };
    let plugin_source_dir =
        resolve_staged_plugin_root(staging_path, has_root_plugin_yaml, candidates)?;

    let contract_yaml =
        std::fs::read_to_string(plugin_source_dir.join("plugin.yaml")).map_err(|e| {
            PluginError::ManifestInvalid {
                path: "plugin.yaml".to_string(),
                message: e.to_string(),
            }
        })?;
    let contract = parse_and_validate_plugin_yaml(&contract_yaml)?;

    Ok(StagedPluginArchive {
        temp_dir,
        state_path,
        plugins_dir,
        plugin_source_dir,
        contract,
    })
}

/// Validates preconditions, commits staged files to `plugins/<id>`, and saves state.
///
/// # Purity
/// Impure synchronous filesystem commit and state persistence (intended for `tokio::task::spawn_blocking`).
pub(super) fn commit_staged_plugin(
    staged: StagedPluginArchive,
    is_job_active: bool,
    existing_reg_source: Option<&str>,
    now_iso: &str,
) -> Result<PluginBundle, PluginError> {
    let plugin_id = staged.contract.manifest.metadata.id.clone();
    let plugin_version = staged.contract.manifest.metadata.version.clone();

    let store = load_plugin_state(&staged.state_path).unwrap_or_default();
    let existing_state_source = store.plugins.get(&plugin_id).map(|r| r.source.clone());

    validate_installation_preconditions(
        &plugin_id,
        is_job_active,
        existing_reg_source,
        existing_state_source.as_ref(),
    )?;

    let target_dir = staged.plugins_dir.join(&plugin_id);
    if target_dir.exists() {
        std::fs::remove_dir_all(&target_dir).map_err(|e| {
            PluginError::Io(format!(
                "Failed to clean up existing plugin directory: {}",
                e
            ))
        })?;
    }

    let staging_path = staged.temp_dir.path();
    if staged.plugin_source_dir == staging_path {
        let staging_path_buf = staging_path.to_path_buf();
        move_dir_all(&staging_path_buf, &target_dir)?;
    } else {
        move_dir_all(&staged.plugin_source_dir, &target_dir)?;
    }

    let bundle = assemble_user_plugin_bundle(
        target_dir.clone(),
        staged.contract.manifest,
        staged.contract.inputs_spec,
        staged.contract.inputs_raw,
        staged.contract.parameters_raw,
        staged.contract.outputs_raw,
    );

    let persist_result = with_state_file_lock(|| {
        let latest_store = load_plugin_state(&staged.state_path).unwrap_or_default();
        let next_store = with_install_update(&latest_store, &plugin_id, &plugin_version, now_iso);
        save_plugin_state(&staged.state_path, &next_store)
    });
    if let Err(err) = persist_result {
        // Rollback filesystem commit on persistence failure; registry was not mutated yet
        let _ = std::fs::remove_dir_all(&target_dir);
        return Err(err);
    }

    Ok(bundle)
}

/// Moves a directory tree to `to`, falling back to recursive copy when rename fails across filesystems.
///
/// # Purity
/// Impure filesystem mutation helper.
pub(super) fn move_dir_all(from: &Path, to: &Path) -> Result<(), PluginError> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            PluginError::Io(format!(
                "Failed to create parent directory {:?}: {}",
                parent, e
            ))
        })?;
    }

    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }

    copy_dir_recursive(from, to)?;
    let _ = std::fs::remove_dir_all(from);
    Ok(())
}

/// Recursively copies files and subdirectories from `src` to `dst`.
///
/// # Purity
/// Impure filesystem I/O helper.
fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), PluginError> {
    std::fs::create_dir_all(dst)
        .map_err(|e| PluginError::Io(format!("Failed to create directory {:?}: {}", dst, e)))?;

    for entry in std::fs::read_dir(src).map_err(|e| PluginError::Io(e.to_string()))? {
        let entry = entry.map_err(|e| PluginError::Io(e.to_string()))?;
        let entry_path = entry.path();
        let target_path = dst.join(entry.file_name());

        if entry_path.is_dir() {
            copy_dir_recursive(&entry_path, &target_path)?;
        } else {
            std::fs::copy(&entry_path, &target_path).map_err(|e| {
                PluginError::Io(format!(
                    "Failed to copy file {:?} to {:?}: {}",
                    entry_path, target_path, e
                ))
            })?;
        }
    }
    Ok(())
}

/// Verifies a ZIP entry path against Zip-Slip path traversal vulnerability.
///
/// Enforces enclosed names and verifies the target path remains within `dest_dir`.
///
/// # Purity
/// Impure archive extraction and filesystem write/permission helper.
pub(super) fn verify_and_extract_entry(
    entry: &mut zip::read::ZipFile,
    dest_dir: &Path,
) -> Result<PathBuf, PluginError> {
    if let Some(mode) = entry.unix_mode() {
        if (mode & 0o170000) == 0o120000 {
            return Err(PluginError::SecurityViolation(format!(
                "Symlinks are prohibited in plugin archives: {}",
                entry.name()
            )));
        }
    }

    let enclosed = entry.enclosed_name().ok_or_else(|| {
        PluginError::SecurityViolation(format!("Zip-Slip attempt: {}", entry.name()))
    })?;

    let target_path = dest_dir.join(enclosed);

    if !target_path.starts_with(dest_dir) {
        return Err(PluginError::SecurityViolation(format!(
            "Path escapes sandbox: {}",
            entry.name()
        )));
    }

    if entry.is_dir() || entry.name().ends_with('/') {
        std::fs::create_dir_all(&target_path).map_err(|e| {
            PluginError::Io(format!("Failed to create dir {:?}: {}", target_path, e))
        })?;
    } else {
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                PluginError::Io(format!("Failed to create parent dir {:?}: {}", parent, e))
            })?;
        }
        let mut outfile = std::fs::File::create(&target_path).map_err(|e| {
            PluginError::Io(format!("Failed to create file {:?}: {}", target_path, e))
        })?;
        std::io::copy(entry, &mut outfile).map_err(|e| {
            PluginError::Io(format!("Failed to write file {:?}: {}", target_path, e))
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = entry.unix_mode() {
                let _ = std::fs::set_permissions(
                    &target_path,
                    std::fs::Permissions::from_mode(mode & 0o777),
                );
            }
        }
    }

    Ok(target_path)
}
