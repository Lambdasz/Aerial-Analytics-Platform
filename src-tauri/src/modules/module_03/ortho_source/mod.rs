//! Atomic module for orthomosaic and JPG/PNG raster imagery.
//!
//! Organized by domain responsibility:
//! - [`import_raster`]: Option A import pipeline (JPG/PNG decoding, EXIF, Sidecar JSON, ESRI World File).
//! - [`import_geotiff`]: Option B import pipeline and GeoTIFF header/tile inspection.
//! - [`clipper`]: Georeferenced orthomosaic clipping and tiled slicing for AOIs and plots.
//! - [`imaging`]: Shared resampling, adaptive display encoding, and preflight validation.
//! - [`storage`]: SQLite ORM persistence, project scope rules, and layer synchronization.
//! - [`runtime`]: Async import job lifecycle (`CancellationToken`) and `.app.lock` single-instance guard.

pub mod clipper;
pub mod imaging;
pub mod import_geotiff;
pub mod import_raster;
pub mod runtime;
pub mod storage;

pub mod ortho_constants;
pub mod ortho_import_ipc_cmd;
pub mod ortho_import_ipc_struct;
pub mod ortho_metadata_struct;

#[cfg(test)]
mod tests;

// External facade re-exports consumed outside `ortho_source`
pub use ortho_import_ipc_cmd as commands;
pub use ortho_metadata_struct as types;
pub use runtime::job_lifecycle_io as job_manager;
pub use runtime::process_instance_lock_io as instance_lock;
pub use storage::ortho_scope_logic;
pub use storage::ortho_storage_io as store;
