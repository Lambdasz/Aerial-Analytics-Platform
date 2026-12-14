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
//! ├── orm/                          # Pure Diesel ORM persistence layer (MapStore, orm_schema, type-safe DDL builder, migrations)
//! ├── ipc_handler.rs                # Centralized IPC wrappers, primary-instance guard, and serde helpers
//! ├── session_scope_logic.rs        # Pure project/session scope filtering for AOI & annotations
//! ├── storage_utils.rs              # Binary asset storage root resolution and filename sanitization
//! ├── error.rs                      # MapControllerError and OrthoImportError domain errors
//! ├── state.rs                      # Module03State storage root and orthomosaic facade
//! ├── aoi/                          # Area of Interest (AOI) domain (ORM `aoi`)
//! ├── annotations/                  # User vector annotations domain (ORM `annotation`)
//! ├── geometry/                     # Pure geospatial math (Haversine, Shoelace, projection, validation)
//! ├── layers/                       # Map layer metadata and rendering state (ORM `layer`)
//! ├── ortho_source/                 # Orthomosaic GeoTIFF/raster pipeline (ORM `ortho_image`, `import_job`)
//! ├── photos/                       # Geotagged drone photo markers (Module 01 `image` JOIN `session`)
//! └── sp_result/                    # Spatial AI results domain (ORM `sp_result`, `sp_result_feature`)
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
//! |  geotiff_reader.rs, ortho_source/pipeline/, aoi/builder.rs   |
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
//! The following 32 Tauri IPC commands are registered under `map_controller`:
//!
//! - **Geometry & Measurement**:
//!   - [`measure_distance`](geometry::commands::measure_distance) — Computes distance across coordinate points.
//!   - [`measure_area`](geometry::commands::measure_area) — Computes Shoelace area for polygon coordinates.
//!   - [`measure_perimeter`](geometry::commands::measure_perimeter) — Computes geodesic perimeter for polygon.
//! - **Area of Interest (AOI)**:
//!   - [`save_aoi`](aoi::commands::save_aoi) — Validates, computes metrics, and upserts AOI feature in SQLite.
//!   - [`get_saved_aois`](aoi::commands::get_saved_aois) — Lists all stored AOI polygons.
//!   - [`delete_saved_aoi`](aoi::commands::delete_saved_aoi) — Deletes an AOI polygon from SQLite.
//! - **Map Layers**:
//!   - [`get_saved_layers`](layers::commands::get_saved_layers) — Lists all registered map layer records.
//!   - [`upsert_layer_state`](layers::commands::upsert_layer_state) — Persists visibility/opacity/z-index for a single layer.
//!   - [`save_layers_order`](layers::commands::save_layers_order) — Persists stacked layer z-index order atomically.
//! - **Vector Annotations**:
//!   - [`create_annotation_cmd`](annotations::commands::create_annotation_cmd) — Creates and persists user annotation.
//!   - [`get_saved_annotations`](annotations::commands::get_saved_annotations) — Lists stored vector annotations scoped by project/session.
//!   - [`update_annotation_cmd`](annotations::commands::update_annotation_cmd) — Updates an existing vector annotation.
//!   - [`delete_annotation_cmd`](annotations::commands::delete_annotation_cmd) — Removes vector annotation from storage.
//! - **Spatial AI Results**:
//!   - [`get_saved_spatial_results`](sp_result::commands::get_saved_spatial_results) — Loads full spatial result trees.
//!   - [`get_saved_spatial_results_summary`](sp_result::commands::get_saved_spatial_results_summary) — Loads lightweight result summaries.
//!   - [`get_saved_spatial_result`](sp_result::commands::get_saved_spatial_result) — Loads single spatial result by ID.
//!   - [`update_saved_spatial_result`](sp_result::commands::update_saved_spatial_result) — Updates result metadata and syncs photos.
//!   - [`count_spatial_result_dependents`](sp_result::commands::count_spatial_result_dependents) — Counts dependent layers.
//!   - [`delete_saved_spatial_result`](sp_result::commands::delete_saved_spatial_result) — Deletes spatial result from storage.
//! - **Orthomosaic Rasters**:
//!   - [`list_ortho_images`](ortho_source::commands::list_ortho_images) — Lists all registered orthomosaics.
//!   - [`get_ortho_image`](ortho_source::commands::get_ortho_image) — Fetches single orthomosaic metadata.
//!   - [`update_ortho_image`](ortho_source::commands::update_ortho_image) — Updates name or bounds of orthomosaic.
//!   - [`get_ortho_cascade_summary`](ortho_source::commands::get_ortho_cascade_summary) — Summarizes dependent layers.
//!   - [`delete_ortho_image`](ortho_source::commands::delete_ortho_image) — Performs cascade deletion of orthomosaic.
//!   - [`start_import_ortho_job`](ortho_source::commands::start_import_ortho_job) — Starts async dual-mode orthomosaic import.
//!   - [`cancel_import_job`](ortho_source::commands::cancel_import_job) — Cancels running import job.
//!   - [`get_import_job_status`](ortho_source::commands::get_import_job_status) — Polls job status from SQLite `import_job`.
//!   - [`get_instance_status`](ortho_source::commands::get_instance_status) — Reports whether process is primary instance.
//!   - [`inspect_geotiff_header`](ortho_source::commands::inspect_geotiff_header) — Fast pre-validation of GeoTIFF header.
//! - **Drone Photos**:
//!   - [`get_photos`](photos::commands::get_photos) — Retrieves drone photo capture markers.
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
pub mod error;
pub mod geometry;
pub mod ipc_handler;
pub mod layers;
pub mod orm;
pub mod ortho_source;
pub mod photos;
pub mod session_scope_logic;
pub mod sp_result;
pub mod state;
pub mod storage_utils;
pub mod types;

#[cfg(test)]
pub(crate) mod tests;

pub use orm::{db_io, orm_schema, MapStore};
