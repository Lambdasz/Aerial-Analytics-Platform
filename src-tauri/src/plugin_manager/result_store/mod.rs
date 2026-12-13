//! Module 2 per-image plugin result persistence backed by Diesel ORM.
//!
//! Downstream modules (Module 10 temporal change, Module 11 dashboards) read
//! published plugin metrics and artifact paths from `plugin_image_result`,
//! keyed by `(image_id, plugin_id)`.
//!
//! ## Purity Boundary
//!
//! - **Pure Core** (`models`): DTOs, Diesel row structs, JSON fallback decoding,
//!   and metric/artifact selection helpers (`zero I/O`).
//! - **Imperative Shell** (`queries`, `store`): Diesel query execution against SQLite
//!   and lazy managed [`ResultStore`] connection state.
//! - **Isolated Legacy Adapter** (`legacy_compat`): temporary compatibility wrapper
//!   for external modules still holding `&rusqlite::Connection`.

mod legacy_compat;
mod library_read;
mod models;
mod queries;
mod schema;
mod store;

pub use legacy_compat::{
    all_artifacts, delete_for_image, latest_artifact, latest_artifact_for_plugin, latest_for_image,
    latest_metric, migrate_result_schema, stored_artifacts_for_images, upsert_result,
};
pub use models::{ImagePluginResult, ResultStoreError, StoredArtifact};
pub use store::ResultStore;

#[cfg(test)]
mod tests;
