//! # Domain 2: Lifecycle & State Persistence
//!
//! **Role**: Plugin Lifecycle & Package Manager (Pure Core + Imperative Shell & Facade)
//!
//! Responsible for:
//! - M2.4: Safe ZIP archive installation with Zip-Slip path traversal defense
//! - M2.5: Enable/disable plugin status toggling
//! - Uninstallation and removal of user-installed plugins
//! - Atomic persistence of mutable state (`plugin_state.yaml`)
//!
//! ## Purity Boundary
//!
//! Pure domain logic (plugin ID validation, staged root resolution, precondition
//! checks, parameter validation, immutable state transitions, and removal
//! planning) lives in `install_validator` and `state_planner`. All
//! filesystem I/O, ZIP archive extraction, `tokio::sync::RwLock` state
//! synchronization, clock reads, UUID temporary naming, and blocking validation
//! dispatch live in `state_io`, `archive_io`, and `operations_io`.
//! Tauri IPC command wrappers live in `commands::plugins`.
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/02_DOMAIN_2_LIFECYCLE_STATE.md`

mod archive_io;
mod install_validator;
mod operations_io;
mod state_io;
mod state_planner;
#[cfg(test)]
mod tests;

pub(crate) use operations_io::{
    install_plugin_internal, remove_plugin_internal, set_plugin_status_internal,
    set_plugins_status_internal, update_plugin_config_internal,
};
pub(crate) use state_io::{
    apply_state_to_registry, default_state_path, load_plugin_state, save_plugin_state,
    with_state_file_lock,
};
