//! # Plugin assets: large files downloaded on request
//!
//! A plugin lists the big files it needs but does not ship (model weights)
//! under `assets:` in `plugin.yaml`: a relative `path`, an `https` `url`, the
//! file's `sha256` and exact `size_bytes`. Built-in and `.zip` plugins work the
//! same way, so a `.zip` stays small.
//!
//! - Files live in `<app-data-dir>/plugin_assets/<plugin id>/<path>`, never in
//!   the plugin's own folder, which may be read-only.
//! - Every plugin process gets that folder in `AAP_PLUGIN_ASSETS_DIR`; a
//!   plugin looks there for `path` before its own folder.
//! - Nothing downloads by itself: the user confirms each download (the UI
//!   shows host and size), it runs as a `PluginAssetDownload` background task
//!   with progress and cancel, and a file is kept only when its size and
//!   SHA-256 match (written to `<file>.part`, then renamed).
//!
//! [`core`] is pure (validation, paths, planning, the integrity check);
//! [`download_io`] is the imperative shell (status probes, HTTP, files) and
//! [`task_io`] runs it as a background task.

pub mod core;
pub mod download_io;
pub mod task_io;
#[cfg(test)]
mod tests;

pub use core::{AssetStatusDto, ASSETS_ENV};
pub use download_io::{
    apply_assets_env, asset_root, asset_statuses, download_missing_assets, init_asset_root,
};
pub use task_io::start_download_task;
