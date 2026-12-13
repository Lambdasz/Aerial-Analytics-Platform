//! # Domain 1: Discovery, Registry & Health Check
//!
//! **Role**: Plugin Lifecycle & Package Manager (Pure Core + Imperative Shell & Facade)
//!
//! Responsible for:
//! - M2.2: Plugin Registration & indexing
//! - M2.3: Plugin Discovery (scan directory, validate manifest & sub-contracts)
//! - Querying compatible plugins based on image/AOI target
//! - Running fast environment/dependency healthcheck
//!
//! Refer to: `src-tauri/src/plugin_manager/DOCS/01_DOMAIN_1_DISCOVERY_REGISTRY.md`

mod discovery_core;
mod discovery_io;
mod healthcheck_io;
mod index;
mod manifest_validator;
pub mod roots;
mod section_validators;
#[cfg(test)]
mod tests;

pub(crate) use discovery_io::{
    discover_plugins, get_installed_plugins_internal, get_plugin_details_internal,
    query_compatible_plugins_internal, reload_plugins_internal,
};
pub(crate) use healthcheck_io::check_plugin_health_internal;
#[allow(unused_imports)]
pub(crate) use healthcheck_io::execute_healthcheck;
#[allow(unused_imports)]
pub(crate) use index::is_safe_relative_path;
pub use index::{is_compatible, PluginRegistry};
pub(crate) use manifest_validator::{parse_and_validate_plugin_yaml, ValidatedPluginContract};
