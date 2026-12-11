//! # Module 03: Aerial Image Map Explorer
//!
//! Module 03 provides the interactive geospatial exploration engine for the Aerial Analytics Platform.
//! It is responsible for rendering high-resolution drone orthomosaics, managing Area of Interest (AOI)
//! vector boundaries, inspecting spatial AI detection and classification results, managing user annotations,
//! and supervising SQLite-backed persistence (`aerial.db` via Diesel ORM) alongside
//! binary raster asset storage under `<app-data-dir>/map_storage/images/`.
//!
//! ## 1. Source Code Trees
//!
//! ### Backend Source Tree (`src-tauri/src/modules/module_03/`)
//!
//! ```text
//! src-tauri/src/modules/module_03/
//! ├── mod.rs                        # Root facade, submodule declarations, and architectural documentation
//! ├── db_io.rs                      # Shared Diesel ORM SQLite connection handle (WAL + FK)
//! ├── schema.rs                     # Idempotent SQLite DDL migrations (8 Module 03 tables)
//! ├── orm_schema.rs                 # Diesel table! macros and relational joinable! definitions
//! ├── ipc_handler.rs                # Centralized IPC wrappers, primary-instance guard, and serde helpers
//! ├── storage_utils.rs              # Binary asset storage root resolution and filename sanitization
//! ├── error.rs                      # MapControllerError and OrthoImportError domain errors
//! ├── state.rs                      # Module03State in-memory orthomosaic cache facade
//! ├── aoi/                          # Area of Interest (AOI) domain (SQLite `aoi`)
//! ├── annotations/                  # User vector annotations domain (SQLite `annotation`)
//! ├── geometry/                     # Pure geospatial math (Haversine, Shoelace, projection, validation)
//! ├── layers/                       # Map layer metadata and rendering state (SQLite `layer`)
//! ├── ortho_source/                 # Orthomosaic GeoTIFF/raster pipeline (SQLite `ortho_image`, `import_job`)
//! ├── photos/                       # Geotagged drone photo markers (SQLite `photo` + Module 01 `image`)
//! └── sp_result/                    # Spatial AI results domain (SQLite `sp_result`, `sp_result_feature`)
//! ```
//!
//! ### Frontend Source Tree (`src/modules/module-03/`)
//!
//! ```text
//! src/modules/module-03/
//! ├── index.ts                      # Module entrypoint re-exporting primary components and hooks
//! ├── atoms/                        # Stateless UI primitives (StatusBadge)
//! ├── molecules/                    # Simple UI compositions (AoiCardItem, OrthoCardItem, ResultPhoto)
//! ├── organisms/                    # Complex units (AoiToolbar, LayerManager, MapCanvas, MapLeftPanel)
//! ├── pages/                        # Full layout container (MapPage)
//! ├── hooks/                        # Custom React hooks (useAOI, useAnnotations, useSpatialResultLayers)
//! ├── services/                     # IPC transport layer (api.ts wrapping invokeMap in error.ts)
//! ├── types/                        # TypeScript domain interfaces
//! ├── lib/                          # Pure algorithms (aoiCalculations, fieldResolution, geoJson)
//! ├── config/                       # Basemap tile provider configurations
//! └── store/                        # Cross-component state stores (ImageSyncContext)
//! ```
//!
//! ## 2. Architecture & Layered Model
//!
//! Module 03 enforces a strict unidirectional layered architecture:
//!
//! ```text
//! +---------------------------------------------------------------+
//! |              Tauri IPC Boundary (map_controller)              |
//! |  Thin handlers: validate inputs, enforce instance lock, map   |
//! +---------------------------------------------------------------+
//!                                |
//!                                v
//! +---------------------------------------------------------------+
//! |               Domain Service & Pipeline Layer                 |
//! |  geotiff_reader.rs, image_pipeline.rs, aoi/builder.rs        |
//! +---------------------------------------------------------------+
//!                                |
//!                                v
//! +---------------------------------------------------------------+
//! |               SQLite ORM & Binary Asset Layer                 |
//! |  Diesel ORM (`aerial.db`: 8 tables) + binary raster assets    |
//! +---------------------------------------------------------------+
//! ```
//!
//! ## 3. Persistence Layout (SQLite + Binary Raster Assets)
//!
//! All structured metadata and state live in SQLite (`<app-data-dir>/aerial.db`):
//! - `aoi`, `annotation`, `layer`, `photo`, `sp_result`, `sp_result_feature`, `ortho_image`, `import_job`.
//!
//! Disk storage under `<app-data-dir>/map_storage/` holds **only** binary assets and runtime locks (zero JSON persistence):
//!
//! ```text
//! map_storage/
//! ├── .app.lock                     # Single-instance primary PID lock file
//! ├── images/{id}/                  # Binary orthomosaic files (original.*, display.png / display.jpg)
//! ├── images/result_image/          # Binary analysis preview photos
//! ├── images/.staging_*             # Ephemeral RAII staging folders cleaned on crash/cancel
//! └── images/.trash_*               # Temporary 2-phase deletion quarantine folders
//! ```
//!
//! ## 4. Tauri IPC Command Index
//!
//! The following 39 Tauri IPC commands are registered under `map_controller`:
//!
//! - **Geometry & Measurement**:
//!   - [`measure_distance`](geometry::commands::measure_distance) — Computes distance across coordinate points.
//!   - [`measure_area`](geometry::commands::measure_area) — Computes Shoelace area for polygon coordinates.
//!   - [`measure_perimeter`](geometry::commands::measure_perimeter) — Computes geodesic perimeter for polygon.
//! - **Area of Interest (AOI)**:
//!   - [`create_aoi_cmd`](aoi::commands::create_aoi_cmd) — Validates polygon and builds draft AOI feature.
//!   - [`save_new_aoi_cmd`](aoi::commands::save_new_aoi_cmd) — Constructs, validates, and persists new AOI.
//!   - [`save_aoi`](aoi::commands::save_aoi) — Persists pre-constructed AOI feature to disk.
//!   - [`get_saved_aois`](aoi::commands::get_saved_aois) — Lists all stored AOI polygons.
//!   - [`delete_saved_aoi`](aoi::commands::delete_saved_aoi) — Deletes an AOI polygon from disk.
//! - **Map Layers**:
//!   - [`get_saved_layers`](layers::commands::get_saved_layers) — Lists all registered map layer records.
//! - **Vector Annotations**:
//!   - [`create_annotation_cmd`](annotations::commands::create_annotation_cmd) — Creates and persists user annotation.
//!   - [`get_saved_annotations`](annotations::commands::get_saved_annotations) — Lists all stored vector annotations.
//!   - [`get_annotation_by_id`](annotations::commands::get_annotation_by_id) — Fetches single annotation by ID.
//!   - [`update_annotation_cmd`](annotations::commands::update_annotation_cmd) — Updates an existing vector annotation.
//!   - [`delete_annotation_cmd`](annotations::commands::delete_annotation_cmd) — Removes vector annotation from storage.
//! - **Spatial AI Results**:
//!   - [`save_spatial_result`](sp_result::commands::save_spatial_result) — Persists AI classification or detection result.
//!   - [`get_saved_spatial_results`](sp_result::commands::get_saved_spatial_results) — Loads full spatial result trees.
//!   - [`get_saved_spatial_results_summary`](sp_result::commands::get_saved_spatial_results_summary) — Loads lightweight result summaries.
//!   - [`get_saved_spatial_result`](sp_result::commands::get_saved_spatial_result) — Loads single spatial result by ID.
//!   - [`update_saved_spatial_result`](sp_result::commands::update_saved_spatial_result) — Updates result metadata and syncs photos.
//!   - [`count_spatial_result_dependents`](sp_result::commands::count_spatial_result_dependents) — Counts dependent layers.
//!   - [`delete_saved_spatial_result`](sp_result::commands::delete_saved_spatial_result) — Deletes spatial result from storage.
//!   - [`check_spatial_result_manual_edits`](sp_result::commands::check_spatial_result_manual_edits) — Checks for manual edits.
//! - **Orthomosaic Rasters**:
//!   - [`list_ortho_images`](ortho_source::commands::list_ortho_images) — Lists all registered orthomosaics.
//!   - [`get_ortho_image`](ortho_source::commands::get_ortho_image) — Fetches single orthomosaic metadata.
//!   - [`update_ortho_image`](ortho_source::commands::update_ortho_image) — Updates name or bounds of orthomosaic.
//!   - [`get_ortho_cascade_summary`](ortho_source::commands::get_ortho_cascade_summary) — Summarizes dependent layers.
//!   - [`delete_ortho_image`](ortho_source::commands::delete_ortho_image) — Performs cascade deletion of orthomosaic.
//!   - [`save_image_from_path`](ortho_source::commands::save_image_from_path) — Deprecated stub directing to async job.
//!   - [`get_saved_images`](ortho_source::commands::get_saved_images) — Legacy listing of stored images.
//!   - [`delete_saved_image`](ortho_source::commands::delete_saved_image) — Legacy image deletion command.
//!   - [`import_ortho_image`](ortho_source::commands::import_ortho_image) — Legacy sync import command.
//!   - [`start_import_ortho_job`](ortho_source::commands::start_import_ortho_job) — Starts async dual-mode orthomosaic import.
//!   - [`cancel_import_job`](ortho_source::commands::cancel_import_job) — Cancels running import job.
//!   - [`get_import_job_status`](ortho_source::commands::get_import_job_status) — Polls job status from SQLite `import_job`.
//!   - [`get_instance_status`](ortho_source::commands::get_instance_status) — Reports whether process is primary instance.
//!   - [`inspect_geotiff_header`](ortho_source::commands::inspect_geotiff_header) — Fast pre-validation of GeoTIFF header.
//! - **Drone Photos**:
//!   - [`get_photos`](photos::commands::get_photos) — Retrieves drone photo capture markers.
//!   - [`import_photo`](photos::commands::import_photo) — Ingests single drone photo into storage.
//! - **Storage Root**:
//!   - [`get_storage_root_path`](ortho_source::commands::get_storage_root_path) — Canonical path of `map_storage`.
//!
//! ## 5. Data Flow Pipelines
//!
//! ### SQLite to Frontend (Read Direction)
//!
//! ```text
//! [ SQLite: aerial.db (WAL) ] + [ Disk: map_storage/images/ (binary only) ]
//!            |
//!            v
//! [ Domain Storage I/O (Diesel ORM) ]
//!   - Queries typed ORM rows & verifies binary asset presence
//!   - Pure mapping to IPC DTOs
//!            |
//!            v
//! [ Tauri IPC Command Handler ] -> [ Frontend invokeMap ]
//! ```
//!
//! ### Frontend to SQLite (Write Direction)
//!
//! ```text
//! [ Frontend IPC Mutation Request ]
//!            |
//!            v
//! [ require_primary_instance Guard ]
//!   - Rejects secondary read-only windows
//!            |
//!            v
//! [ Pure Validation & Mapping ]
//!   - Enforces WGS84 bounds, geometry validation, immutable fields
//!            |
//!            v
//! [ Diesel ORM ACID Transaction (`aerial.db`) ]
//!   - Atomic multi-table commit (e.g. `ortho_image` + `layer` + `import_job`)
//! ```
//!
//! ## 6. Error Models
//!
//! Domain errors are modeled cleanly and mapped to `CommandError` across IPC boundaries:
//! - [`error::MapControllerError`]: Core storage, geometry, and validation errors.
//! - [`error::OrthoImportError`]: Specialized errors during GeoTIFF reading, projection, or tiling.
//!
//! ## 7. Concurrency & Lifecycle
//!
//! - **Single-Instance Lock**: Managed by [`ortho_source::instance_lock`]. Primary process owns `map_storage/.app.lock`.
//! - **Job Registry**: Background tasks are coordinated via [`ortho_source::job_manager`] using `CancellationToken`.
//! - **Startup Reconcile**: Handled by [`ortho_source::store::reconcile_storage_layers`], resolving `.trash_*` folders and auto-healing layers.
//!
//! ## 8. Engineering Conventions
//!
//! - **Single Source of Truth in SQLite**: All persistent metadata and job records live in `aerial.db` via Diesel ORM; never persist state to JSON files.
//! - **Special Folders**: Dot-prefixed folders (`.staging_*`, `.trash_*`) indicate ephemeral runtime staging/quarantine directories for binary rasters.
//! - **Pure Core / Imperative Shell**: Keep validation, projection, geometry, and ORM row mappers pure; isolate SQLite and filesystem I/O in `*_io.rs` modules.

pub mod annotations;
pub mod aoi;
pub mod db_io;
pub mod error;
pub mod geometry;
pub mod ipc_handler;
pub mod layers;
pub mod orm_schema;
pub mod ortho_source;
pub mod photos;
pub mod schema;
pub mod sp_result;
pub mod state;
pub mod storage_utils;
pub mod types;

#[cfg(test)]
mod db_io_tests;
#[cfg(test)]
mod ipc_handler_tests;
#[cfg(test)]
mod schema_tests;

pub use schema::{backfill_annotation_metrics, migrate_map_schema};
