//! # Aerial Analytics Platform
//!
//! Desktop application for processing and analysing RGB aerial imagery
//! captured by standard drones. Built with [Tauri](https://tauri.app) and
//! Blueprint.js, the platform uses a **plugin-based architecture** so analytical
//! capabilities can be added independently without modifying the core system.
//!
//! ---
//!
//! ## Project Brief
//!
//! ### Lecturer's Main Task
//!
//! - Ensure that the project and its outcomes are verifiable.
//! - Ensure that functional thinking has been properly implemented throughout the development process.
//! - Ensure that the project is ready for open source development.
//!
//! ### Technology
//!
//! Blueprint.js (for interface and light computation) + Tauri + Python (if necessary for AI).
//!
//! ### Planned Features per Module
//!
//! The *possible features* below are the original brief's scope. Implementation
//! status lives in each `## Module N` section further down.
//!
//! #### Module 1 — Aerial Image & Project Manager
//!
//! Develop the core system for organizing aerial imagery, projects, acquisition sessions, and associated metadata.
//!
//! **Possible Features:**
//!
//! - **Project Management**: Create, update, and organize aerial monitoring projects.
//! - **RGB Image Import**: Import and organize aerial images captured using standard drones.
//! - **Image Metadata Extraction**: Extract available metadata such as GPS coordinates, acquisition date, altitude, and image resolution.
//! - **Flight Session Management**: Organize images according to flight or acquisition sessions.
//! - **Image Quality Checking**: Identify images with blur, poor exposure, or missing metadata.
//! - **Dataset Summary**: Provide statistics about images and acquisition sessions.
//!
//! #### Module 2 — Plugin System & Extension Manager
//!
//! Develop a plugin architecture that allows analytical capabilities to be installed, registered, configured, executed, enabled, disabled, and removed without modifying the core platform.
//!
//! **Possible Features:**
//!
//! - **Plugin Interface Definition**: Define a standard interface that all analytical plugins must follow.
//! - **Plugin Registration**: Register plugin name, version, description, supported input, and output.
//! - **Plugin Discovery**: Automatically detect available plugins.
//! - **Plugin Installation**: Allow users to add new plugins to the platform.
//! - **Plugin Enable and Disable**: Activate or deactivate plugins without deleting them.
//! - **Plugin Configuration**: Allow each plugin to expose configurable parameters.
//! - **Plugin Execution**: Execute plugins using standardized image, project, or area-of-interest inputs.
//! - **Plugin Result Handling**: Receive and standardize plugin outputs.
//! - **Plugin Error Isolation**: Prevent a failed plugin from crashing the core platform.
//! - **Plugin Information Viewer**: Display installed plugins and their capabilities.
//!
//! #### Module 3 — Aerial Image Map Explorer
//!
//! Develop an interactive geospatial environment for exploring aerial images and their associated locations.
//!
//! **Possible Features:**
//!
//! - **Geo-Referenced Image Explorer**: Display aerial images according to their GPS locations.
//! - **Image Location Marker**: Show where each image was captured.
//! - **Area of Interest Selection**: Allow users to define specific areas for analysis.
//! - **Layer Management**: Display imagery, boundaries, annotations, and analytical results.
//! - **Spatial Measurement**: Measure distance, area, and perimeter.
//! - **Spatial Annotation**: Mark and annotate locations or areas of interest.
//!
//! #### Module 4 — RGB Vegetation Detection Plugin
//!
//! Develop a plugin for identifying vegetation from standard RGB aerial imagery.
//!
//! **Possible Features:**
//!
//! - **Vegetation Detection**: Separate vegetation from non-vegetation areas.
//! - **RGB Vegetation Indices**: Apply RGB-based indices such as ExG, ExR, or VARI.
//! - **Vegetation Mask Generation**: Generate vegetation masks from aerial imagery.
//! - **Green Pixel Analysis**: Analyze vegetation based on RGB color characteristics.
//! - **Detection Threshold Configuration**: Allow users to adjust detection parameters.
//! - **Detection Visualization**: Generate results that can be displayed by the platform.
//! - **Plugin-Compatible Output**: Return standardized masks, statistics, and metadata.
//!
//! #### Module 5 — Vegetation Coverage Analytics
//!
//! Develop a system for quantifying vegetation coverage using outputs from the RGB Vegetation Detection Plugin.
//!
//! **Possible Features:**
//!
//! - **Vegetation Coverage Estimation**: Calculate the percentage of an area covered by vegetation.
//! - **Vegetation Area Calculation**: Estimate total vegetation-covered area.
//! - **Coverage Classification**: Categorize areas into low, medium, or high vegetation coverage.
//! - **Coverage Zonation**: Divide study areas according to vegetation coverage.
//! - **Plot-Based Coverage Analysis**: Calculate vegetation coverage for individual plots.
//! - **Multi-Plot Comparison**: Compare vegetation coverage among selected plots.
//! - **Coverage Visualization**: Display vegetation coverage statistics and spatial results.
//!
//! #### Module 6 — RGB Vegetation Condition Analysis
//!
//! Develop a system for analyzing visible vegetation conditions using RGB color information.
//!
//! **Possible Features:**
//!
//! - **Green Intensity Analysis**: Analyze differences in vegetation greenness.
//! - **Vegetation Color Analysis**: Analyze RGB color characteristics of detected vegetation.
//! - **Vegetation Condition Classification**: Categorize vegetation into visual condition classes.
//! - **Yellowing Detection**: Identify vegetation areas showing visible yellowing.
//! - **Browning Detection**: Identify vegetation areas showing browning or dry appearance.
//! - **Condition Zonation**: Divide areas according to visually derived vegetation conditions.
//! - **Plot Condition Comparison**: Compare vegetation conditions among selected plots.
//!
//! #### Module 7 — Tree Detection & Counting Plugin
//!
//! Develop a computer vision plugin for detecting and counting visible trees from aerial RGB imagery.
//!
//! **Possible Features:**
//!
//! - **Tree Detection**: Detect individual trees or tree crowns.
//! - **Tree Counting**: Calculate the total number of detected trees.
//! - **Confidence Filtering**: Filter detections according to prediction confidence.
//! - **Tree Location Mapping**: Return spatial locations of detected trees.
//! - **Area-Based Tree Counting**: Count trees within selected plots.
//! - **Tree Density Analysis**: Calculate tree density per unit area.
//! - **Detection Review**: Allow users to inspect and correct detections.
//! - **Plugin-Compatible Output**: Return standardized detections, counts, coordinates, and confidence values.
//!
//! #### Module 8 — RGB Land-Cover Classification Plugin
//!
//! Develop a plugin for classifying visible land-cover types from standard RGB aerial imagery.
//!
//! **Possible Features:**
//!
//! - **Land-Cover Classification**: Classify visible areas into vegetation, bare soil, water, built areas, or other relevant classes.
//! - **Custom Class Definition**: Allow projects to define suitable land-cover categories.
//! - **Land-Cover Mask Generation**: Generate classified masks from aerial images.
//! - **Class Area Calculation**: Calculate the area occupied by each land-cover class.
//! - **Land-Cover Percentage**: Calculate the proportion of each class within a selected area.
//! - **Plot-Based Land-Cover Analysis**: Compare land-cover composition among selected plots.
//! - **Land-Cover Map Generation**: Produce classification results that can be displayed on the platform.
//! - **Plugin-Compatible Output**: Return standardized land-cover classes, masks, statistics, and metadata.
//!
//! #### Module 9 — Area & Plot Analytics
//!
//! Develop a spatial analytical system for defining plots and summarizing analytical results within them.
//!
//! **Possible Features:**
//!
//! - **Plot Definition**: Create or import plot boundaries.
//! - **Area Calculation**: Calculate plot area and perimeter.
//! - **Analysis by Plot**: Aggregate analytical results within individual plot boundaries.
//! - **Plot Statistics**: Calculate summary statistics for each plot.
//! - **Multi-Plot Comparison**: Compare indicators among different plots.
//! - **Plot Ranking**: Rank plots according to selected analytical indicators.
//! - **Plot Summary**: Generate a structured analytical summary for each plot.
//!
//! #### Module 10 — Simple Temporal Change Analysis
//!
//! Develop a system for comparing RGB aerial observations captured at different times.
//!
//! **Possible Features:**
//!
//! - **Multi-Date Image Management**: Organize aerial observations according to acquisition date.
//! - **Before-and-After Comparison**: Compare imagery from two observation periods.
//! - **Vegetation Coverage Change**: Calculate changes in vegetation coverage.
//! - **Land-Cover Change**: Identify visible land-cover changes.
//! - **Tree Count Change**: Compare detected tree counts between observation periods.
//! - **Change Magnitude Analysis**: Calculate the amount of observed change.
//! - **Change Area Detection**: Identify locations where significant change has occurred.
//! - **Change Visualization**: Display before-and-after imagery and analytical results.
//!
//! #### Module 11 — Aerial Analytics Dashboard & Reporting
//!
//! Develop an integrated interface for summarizing and communicating results produced by the platform and installed plugins.
//!
//! **Possible Features:**
//!
//! - **Project Analytics Dashboard**: Display important indicators for each project.
//! - **Plugin Result Dashboard**: Display outputs generated by installed analytical plugins.
//! - **Analysis Result Summary**: Summarize results from vegetation, tree, land-cover, plot, and temporal modules.
//! - **Plot Comparison Dashboard**: Compare analytical indicators among selected plots.
//! - **Temporal Summary**: Present changes across observation periods.
//! - **Interactive Result Explorer**: Connect analytical summaries with corresponding images and locations.
//! - **Charts and Statistics**: Present analytical results using charts and summary statistics.
//! - **Report Generation**: Generate structured reports containing maps, figures, and analytical results.
//! - **Data Export**: Export results for GIS, statistical, or further research analysis.
//!
//! ---
//!
//! ## Development Priorities
//!
//! Modules are prioritised by their role in the upcoming presentation and
//! the demo itself:
//!
//! | Priority | Modules | Rationale |
//! |----------|---------|-----------|
//! | **Critical** | 1, 2, 3 | The application does not run without these. |
//! | **High** | 4, 5, 6 (three Rust plugins), 7, 8 | Proves the plugin architecture — without them the demo is just a map. Implementation details still subject to paper review. |
//! | **Medium** | 9, 10 | Simplify plugin usage and analysis; the app works without them, but with more friction. |
//! | **Low** | 11 | Only fully functional once all other modules are complete. |
//!
//! ---
//!
//! ## Module 1 — Aerial Image & Project Manager
//!
//! Core system for organising aerial imagery, projects, acquisition sessions,
//! and associated metadata (EXIF, XMP DJI).
//!
//! ```text
//! Project
//! ├── Session 1
//! │   ├── Image 1
//! │   ├── Image 2
//! │   ├── ...
//! │   └── Image n
//! └── Session 2
//!     ├── Image 1
//!     ├── Image 2
//!     ├── ...
//!     └── Image n
//! ```
//!
//! - `models::image` — shared image types ([`models::ImageMetadata`], [`models::ImageFormat`],
//!   plus the import request/report types).
//! - `modules::module_01::metadata_extractor` — EXIF/XMP DJI metadata extraction
//!   (`extract_metadata`): camera/GPS tags, acquisition timestamp, pixel
//!   dimensions, format sniffing, completeness checks, and the plugin
//!   pre-flight projection.
//! - `modules::module_01::dng_preview` — the JPEG a DNG already stores
//!   (`read_dng_preview`), so a browser can display a DNG with no raw decoder.
//! - `modules::module_01::jpeg_integrity` — checks that a JPEG holds a
//!   complete picture (marker walk, a block count of every scan, and for
//!   progressive JPEGs a check that every coefficient arrived at full
//!   precision, so data cut short and given a new end marker fails); import
//!   passes it the bytes it already read for hashing and rejects failures as
//!   `DamagedImage`.
//! - `modules::module_01::image_importer` — RGB import planning (`import_images`):
//!   per-file classification, filesystem-aware name-conflict detection
//!   (report or auto-suffix), project-scope duplicate detection, and
//!   incomplete-metadata flags.
//! - `modules::module_01::import_io` — copy-on-import I/O (`run_import`,
//!   `analysis_input`): copies accepted images into `<library_root>`, reads
//!   metadata from the copy, writes the row(s), links JPG/DNG stem pairs, and
//!   removes copies when their session is deleted or a startup sweep finds
//!   them orphaned. Folder imports recursively scan nested subdirectories up
//!   to 6 levels deep (skipping hidden folders and symlinked directories while
//!   supporting symlinked image files). Pairing is not limited to files
//!   arriving in the same import call: a candidate with no same-batch
//!   partner is also matched against unpaired images already in the session
//!   (`flight_session::unpaired_images_for_session` +
//!   `image_importer::find_retroactive_sibling`), so a JPEG and its DNG
//!   still link even when imported in two separate, later operations — the
//!   same one-JPEG-one-DNG-per-stem ambiguity guard applies across batches
//!   as within one.
//! - `modules::module_01::orm` — typed SQLite queries for routine project,
//!   session, and image commands.
//! - `modules::module_01::flight_session` — import and session transactions
//!   and the SQLite schema, including the crash-safe image table migration.
//! - `modules::module_01::blur_detection` — Laplacian-variance sharpness
//!   scoring (`compute_blur_score`) on a grayscale buffer downscaled to a
//!   1280px long edge when the source is larger — never upscaled, since that
//!   would smooth away the edges the Laplacian measures and score a small
//!   source as falsely blurry, so a source already below the cap is left
//!   unscored instead. Only JPEGs reach the scorer; no raw decoder exists in
//!   this codebase. `blur_score` is **not** computed during
//!   `import_io::run_import`: the import only queues each new JPEG row (see
//!   `blur_queue`) and the scoring runs afterwards as a background task. A
//!   paired DNG has its score mirrored from its JPEG sibling
//!   (`blur_queue::copy_paired_dng_scores`) once scoring ends; a standalone
//!   DNG with no sibling is never scored, and the count is reported to the
//!   background-task UI as a deliberate skip
//!   (`blur_queue::standalone_dng_count`), not silently dropped.
//!   `is_blurry` is then re-derived for every scored image in the session in
//!   one pass (`flight_session::reclassify_session_blur`, called when a
//!   scoring run ends) from the session's mean/stddev z-score, falling back
//!   to an absolute hard floor only while the session has too few scored
//!   images for a baseline — not frozen per image at insert time, so the
//!   flag depends only on the session's current score set, not on import
//!   order or batch boundaries.
//! - `modules::module_01::blur_queue` — the `blur_queue` side table of JPEGs
//!   still waiting for a score. A queue (instead of "`blur_score IS NULL`")
//!   because NULL also means *too small*, *undecodable* or *imported before
//!   scoring existed*; only queued ids are pending, so an unscorable image is
//!   dequeued for good and a restart resumes exactly the unfinished work.
//! - `modules::module_01::gsd` — `estimate_gsd`, the single ground sample
//!   distance (m/px) estimate, from relative altitude (GPS altitude only as a
//!   flagged fallback) and the 35 mm-equivalent focal length, else an assumed
//!   60° field of view. Import stores it on the `image` row (`gsd_m`,
//!   `gsd_source`) with the camera tags; the executor sends it to plugins as
//!   `metadata.gsd_m`, and Module 3/9/10 footprints scale by it.
//!   `modules::module_01::gsd_backfill` fills older rows once at startup.
//! - `modules::module_01::footprint` — each photo's north-up footprint
//!   `[min_lon, min_lat, max_lon, max_lat]` from its position, pixel size and
//!   `gsd_m` (`aap_geo::photo_bounds`, the shared `crates/aap-geo` crate the
//!   plugins also use). Derived whenever a row is read, never stored; sent to
//!   plugins as `metadata.bounds` and to the frontend as `footprintBounds`,
//!   which Modules 3, 9 and 10 draw instead of computing their own.
//! - `modules::module_01::drone_recipe` — drone metadata recipes (pure):
//!   a closed YAML step language (`aap-drone-recipe/v1`: `map`, `copy`,
//!   `offset`, `scale`, `focal_35mm_from_sensor`, types in
//!   `models::drone_profile`) that reads a non-DJI drone's own tags into the
//!   heading, altitude, gimbal and focal fields. Parsing gives stable error
//!   codes (`INVALID_YAML`, `INVALID_RECIPE`, …) and accepts a
//!   Markdown-fenced LLM reply; a step that cannot act on one image leaves
//!   the field and adds a note. `metadata_extractor::read_raw_tags` lists
//!   every EXIF/XMP tag the recipes read. Import applies the profile that
//!   matches an image's make/model (firmware-pinned first) before the row
//!   and its GSD are built; an image without one is untouched.
//! - `modules::module_01::drone_profile_store` — the `drone_profile` table
//!   (one recipe per make/model/firmware, canonical YAML) and the
//!   `drone_contribution` queue.
//! - `modules::module_01::drone_prompt`, `drone_checks`,
//!   `drone_contribution` (pure) and `drone_profile_io` (shell) — the
//!   no-API-key LLM workflow: a YAML request the user copies into any LLM
//!   (position, serial and owner values redacted), a dry run whose checks
//!   compare the recipe's heading with the GPS track and its GSD and
//!   footprint overlap with a survey flight, follow-up YAML for a refused
//!   recipe, re-applying profiles to a stored session, and the contribution
//!   payload (recipe, tag names, check numbers, a cleaned name, pseudonym
//!   or `anonymous`; never photos, positions or ids).
//! - `modules::module_01::camera_heading` — `camera_heading_deg`, the camera
//!   direction stored as `image.heading_deg`: EXIF `GPSImgDirection`, else the
//!   XMP gimbal yaw, else the flight yaw. Module 3 and 9 rotate photo
//!   footprints by it. `modules::module_01::heading_backfill` reads it once
//!   for older rows at startup (`heading_checked` marks rows already read).
//! - `modules::module_01::blur_task` — `score_pending`, which drains one
//!   session's queue on up to 4 scoped worker threads with a cooperative
//!   cancel flag checked between images.
//! - `services::background_tasks` — the `BackgroundTasks` registry (Tauri
//!   managed state, separate from the plugin job tracker) holding a
//!   `models::background_task::TaskSnapshot` per task.
//!   `commands::background_tasks` runs blur scoring as such a task, emits the
//!   `background-task-updated` event after every change, and resumes queued
//!   work at startup (primary app instance only).
//! - `commands::session` — flight session Tauri commands.
//! - `commands::import` — copy-on-import commands (`import_images`,
//!   `get_analysis_input`) and the `import-progress` event.
//! - `commands::image_preview` — serves a `.jpg`/`.jpeg`/`.dng` as a
//!   base64-encoded JPEG preview over IPC.
//! - `commands::drone_profiles` — drone profile and raw tag commands.
//! - `commands::background_tasks` — list, cancel and clear background tasks.
//!   It also supports retrying durable blur finalization.
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `import_images` | Copy picked JPG/DNG files into the app library and record them in a session |
//! | `get_duplicate_matches` | Resolve retained filenames and owning sessions for image IDs within a project |
//! | `get_analysis_input` | Return the image a plugin may analyse (JPEG, or a DNG's same-stem JPEG) |
//! | `preview_image` | Return a displayable JPEG preview of an aerial image (JPEG as-is or downscaled, DNG from its stored preview) |
//! | `thumbnail_image` | Return a small cached thumbnail of an aerial image (its EXIF thumbnail when present, otherwise a 160 px resize) |
//! | `thumbnail_source_image` | Return a small uncached thumbnail of a file picked for import, before it is in the library (same EXIF-or-160 px rule, any path, blocking thread) |
//! | `create_session` | Create a new flight session |
//! | `get_session` | Fetch a session by id |
//! | `get_sessions_by_project` | List sessions for a project |
//! | `get_project_image_stats` | Count stored project images and average their available sharpness scores |
//! | `update_session_name` | Rename a session |
//! | `update_session_status` | Update a session's status |
//! | `assign_image_to_session` | Associate an image with a session |
//! | `recalculate_session_date_range` | Recompute optional capture dates from assigned images |
//! | `delete_session` | Delete a session |
//! | `delete_image` | Delete one image and move its library copy to the trash (requires `confirm`) |
//! | `move_image_to_session` | Move one image (row and file) into another session of the same project |
//! | `copy_image_to_session` | Copy one image (row and file) into another session of the same project |
//! | `get_image_metadata` | Read EXIF and XMP from a stored image's file (exposure and DJI tags the row does not keep) |
//! | `get_image_raw_tags` | List every EXIF and XMP tag of a stored image as text (`EXIF:<Tag>`, `XMP:<prefix>:<Name>`), GPS included |
//! | `list_drone_profiles` | List the stored drone metadata profiles |
//! | `save_drone_profile` | Validate recipe YAML and store it as the profile of its drone (replacing the old one) |
//! | `delete_drone_profile` | Delete one drone metadata profile |
//! | `list_session_drones` | List a session's drones (make/model) with images lacking telemetry and their stored profile |
//! | `build_drone_prompt` | Build the YAML request a user pastes into any external LLM (position, serial and owner values redacted) |
//! | `build_drone_feedback` | Build the follow-up YAML for the LLM after a refused or flagged recipe |
//! | `preview_drone_recipe` | Dry-run recipe YAML on a session's images: heading vs GPS track, GSD range, footprint overlap, required fields, step notes |
//! | `apply_drone_profiles_to_session` | Re-apply stored profiles to a session's images and update heading, altitudes, focal lengths and GSD |
//! | `build_drone_contribution` | Show exactly what sharing a profile would send (recipe, tag names, check numbers, credit) |
//! | `queue_drone_contribution` | Queue that payload locally until the community server exists (refused for a failing recipe) |
//! | `list_drone_contributions` | List queued contributions |
//! | `delete_drone_contribution` | Delete one queued contribution |
//! | `list_background_tasks` | List background tasks (blur scoring), live ones first |
//! | `cancel_background_task` | Ask a running task to stop; unfinished images stay queued for the next launch |
//! | `retry_blur_task` | Retry queued scoring or durable blur finalization for a session |
//! | `clear_finished_background_tasks` | Forget finished tasks and return their ids |
//!
//! **Status**: Drone metadata profiles are implemented and unit tested:
//! recipe language, raw tags, storage, import-time and per-session
//! application, the copy/paste LLM workflow with dry-run checks, and a
//! local contribution queue (the session view's Drone profiles dialog).
//! Sending queued contributions to a community server is not built yet.
//! Flight session commands, metadata extraction (JPEG and DNG),
//! import planning, copy-on-import I/O and the schema migration are
//! implemented and unit tested. `import_images` copies picked images into the
//! app-owned library (`<app-data-dir>/library`, override `AAP_LIBRARY_ROOT`)
//! and stores the copy's absolute path, so the source folder may later be
//! moved or deleted. `get_analysis_input` resolves the row a plugin may
//! analyse; a DNG with no same-stem JPEG is imported but reported as not
//! analysis-ready, because Module 1 does not decode raw pixels.
//! `read_dng` extracts metadata and `read_dng_preview` reads the embedded
//! JPEG served by `preview_image`. The import report identifies skipped folders
//! and damaged metadata. Capture ranges use dated images and are absent when a
//! session has no known capture time.
//!
//! A background task scores imported JPEGs, mirrors scores to paired DNGs,
//! and updates session-relative blur flags. Progress arrives through
//! `background-task-updated`. Standalone DNGs count as skipped. A cancelled
//! or failed pass retains unfinished work for the next launch or an explicit retry.
//!
//! ---
//!
//! ## Module 2 — Plugin System & Extension Manager
//!
//! Plugin architecture for installing, registering, configuring, executing,
//! enabling, disabling, and removing analytical plugins without modifying the
//! core platform.
//!
//! - [`plugin_manager`] — module overview, architecture, purity boundary, and error isolation.
//! - [`plugin_manager::models`] — pure domain models, DTOs, and `plugin.schema.yaml`-conforming types.
//! - [`plugin_manager::registry`] — discovery I/O (`plugin.yaml`; plugins tagged `demo` start disabled), registry indexing, compatibility queries, and health checks.
//! - [`plugin_manager::lifecycle`] — ZIP installation, `plugin_state.yaml` persistence, and pure planners.
//! - [`plugin_manager::registry::roots`] — where plugins live: `.zip` installs and
//!   `plugin_state.yaml` in `<app-data-dir>/plugins`; a debug build also reads the
//!   repository's `plugins/` as read-only built-ins ([`init_plugin_registry_from_roots`]).
//!   Release builds ship without plugins; `npm run plugins:pack` makes the installable zips.
//!   Only the built-in folder decides what is built in: a `builtin` record left in
//!   `plugin_state.yaml` by an older version is rewritten as `user` at startup.
//! - [`plugin_manager::assets`] — model weights and other large files a plugin lists under
//!   `assets:` (https URL, SHA-256, size): downloaded only after the user confirms, as a
//!   `PluginAssetDownload` background task, into `<app-data-dir>/plugin_assets/<id>/`,
//!   which every plugin process gets in `AAP_PLUGIN_ASSETS_DIR`.
//! - [`plugin_manager::executor`] — request validation against `plugin.yaml` (parameter types/ranges/options and MIME type, before any process starts), async subprocess supervision, progress throttling, and `payload.yaml` / `result.yaml` parsing.
//! - [`plugin_manager::batch`] — pure batch planner and sequential async runner across Project / Session / Image targets integrated with [`services::background_tasks`].
//! - [`plugin_manager::result_store`] — SQLite persistence for per-image plugin metrics and artifacts (`plugin_image_result`).
//! - Plugin run folders live under `<app-data-dir>/plugin_runs/` (`executor::init_job_root`); a startup sweep removes stale ones no stored result references.
//! - `commands::plugins` & `commands::plugin_batch` — thin Tauri IPC command wrappers for Module 2.
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `install_plugin` | Safe extraction and installation of plugin from `.zip` archive |
//! | `remove_plugin` | Permanent uninstallation of user-installed plugin and state cleanup |
//! | `set_plugin_status` | Toggle plugin enabled/disabled status and flush to `plugin_state.yaml` |
//! | `set_plugins_status` | Atomically enable/disable multiple plugins in one `plugin_state.yaml` write |
//! | `update_plugin_config` | Update and persist user custom parameters overrides |
//! | `get_installed_plugins` | Return summary list of all registered plugins |
//! | `reload_plugins` | Rescan plugins directory from disk and rebuild in-memory registry |
//! | `get_plugin_details` | Retrieve full unified `plugin.yaml` contract schemas for a specific plugin |
//! | `query_compatible_plugins` | Filter enabled plugins compatible with target imagery or AOI |
//! | `check_plugin_health` | Execute fast pre-flight dependency healthcheck |
//! | `get_plugin_assets` | List a plugin's downloadable assets and whether each is on disk |
//! | `download_plugin_assets` | Download a plugin's missing assets as a background task (checked against size and SHA-256) |
//! | `start_plugin_job` | Launch an async plugin subprocess |
//! | `start_plugin_batch` | Launch an async background batch of enabled plugins across a project, session, or image |
//! | `abort_plugin_job` | Kill a running plugin subprocess |
//! | `get_job_status` | Poll the lifecycle state of a job |
//! | `get_job_result` | Retrieve the full result of a completed job |
//!
//! **Status**: Core plugin manager domains fully implemented: registry discovery,
//! safe zip installation with Zip-Slip protection, lifecycle state persistence
//! (including atomic bulk toggle), health checks, async isolated subprocess
//! execution, and background batch execution (Project / Session / Image) with
//! per-image SQLite metric storage and deterministic Map Explorer layer updates.
//!
//! ---
//!
//! ## Module 3 — Aerial Image Map Explorer
//!
//! Interactive geospatial environment for exploring aerial images, drawing
//! areas of interest, managing layers, and performing spatial measurements.
//!
//! - `modules::module_03` — full Module 3 backend: AOI, annotations,
//!   geometry/measurement, layers, ortho source management, photos, and
//!   spatial results. See the [`modules::module_03`] module docs for
//!   responsibilities, key functions, data contracts, and the full I/O
//!   reference.
//! - `map_controller` — facade re-export of `modules::module_03` for
//!   backward-compatible call sites.
//! - Turned photo footprints — a flight photo is its north-up box
//!   (`image_bounds`, what plugins map pixels onto) turned clockwise by
//!   `image.heading_deg` about its centre. The map draws photos turned; AOIs
//!   and plots are moved into the photo's frame before a plugin runs, and
//!   `publish_plugin_run` turns the output back with a `models::photo_frame::PhotoFrame`
//!   (`modules::module_03::sp_result::photo_frame_logic`: vector features
//!   turned, raster overlays stored with `rotation_deg`). Plugins are unchanged.
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `measure_distance` / `measure_area` / `measure_perimeter` | Geometry & spatial measurement |
//! | `save_new_aoi_cmd` / `save_aoi` / `get_saved_aois` / `delete_saved_aoi` | AOI lifecycle |
//! | `get_saved_layers` | Layer management |
//! | `create_annotation_cmd` / `get_saved_annotations` / `update_annotation_cmd` / `delete_annotation_cmd` | Annotation CRUD |
//! | `save_spatial_result` / `get_saved_spatial_results` / `delete_saved_spatial_result` | Spatial result integration |
//! | `list_ortho_images` / `start_import_ortho_job` / `delete_ortho_image` | Ortho image management |
//! | `prepare_aoi_ortho_clip` | AOI-scoped orthomosaic single-image clipping for plugin execution |
//! | `get_photos` | Geotagged photo markers |
//! | `get_storage_root_path` | Storage root resolution |
//!
//! **Status**: Fully implemented. AOI, annotations, geometry, layers, ortho
//! images, import jobs, photos, and spatial results persist in SQLite through
//! Diesel (`modules::module_03::db_io`, `modules::module_03::orm_schema`);
//! binary raster files live under `<app-data-dir>/map_storage/images/`
//! (override: `AAP_STORAGE_DIR`) with zero JSON file persistence. The AOI
//! context menu can clip an orthomosaic to an AOI (`prepare_aoi_ortho_clip`,
//! in `commands::aoi_analysis`) and run a plugin on the clip.
//!
//! ---
//!
//! ## Module 4 — RGB Vegetation Detection Plugin
//!
//! Identifies vegetation in standard RGB aerial imagery with the ExG, ExR or
//! VARI index, producing a binary mask, a tinted overlay, and coverage/colour
//! statistics. Footprints fall back to an assumed 60° HFOV when the image has
//! no focal length, so artefacts are georeferenced.
//!
//! ### Plugin Contract
//!
//! | Item | Value |
//! |------|-------|
//! | Architecture | Rust binary plugin (`plugins/rgb-vegetation-detection/`) |
//! | Interface | `plugin.yaml` |
//! | Entrypoint | `bin/main` built from `src/main.rs` |
//! | CLI | `--healthcheck` or `--input <payload.yaml> --output <result.yaml>` |
//! | Execution | isolated subprocess via the Module 2 supervisor |
//! | Progress | completion line on stdout, result YAML file on disk |
//!
//! Entrypoint:
//!
//! ```rust,ignore
//! fn main() -> ExitCode { /* --healthcheck | --input / --output */ }
//! ```
//!
//! **Status**: Implemented (`rgb-vegetation-detection`). ExG/ExR/VARI with
//! configurable threshold, mask + overlay artefacts, unit tests. The build
//! step copying `target/release/main` to `bin/` is documented in the plugin
//! README.
//!
//! ---
//!
//! ## Module 5 — Vegetation Coverage Analytics
//!
//! Quantifies vegetation coverage from a canopy mask: coverage percentage and
//! vegetated area (needs a GSD), low/medium/high classification, an N×N
//! zonation layer, and per-plot coverage with average/highest/lowest ranking.
//!
//! ### Plugin Contract
//!
//! | Item | Value |
//! |------|-------|
//! | Architecture | Rust binary plugin (`plugins/vegetation_coverage_analytics/`) |
//! | Interface | `plugin.yaml` |
//! | Entrypoint | `bin/main` built from `src/main.rs` |
//! | CLI | `--healthcheck` or `--input <payload.yaml> --output <result.yaml>` |
//! | Execution | isolated subprocess via the Module 2 supervisor |
//! | Progress | completion line on stdout, YAML result and GeoJSON/PNG artefacts on disk |
//!
//! Entrypoint:
//!
//! ```rust,ignore
//! fn main() -> ExitCode { /* --healthcheck | --input / --output */ }
//! ```
//!
//! **Status**: Implemented (`vegetation-coverage-analytics`): modular functional
//! architecture (`types`, `indices`, `coverage`, `geo`, `zonation`, `plots`, `pipeline`),
//! mask source `auto` (ExG/ExR/VARI, default) or `file` (Module 4 mask), zonation GeoJSON, plot
//! comparison, unit tests. Artefacts carry WGS 84 bounds for the map.
//!
//! ---
//!
//! ## Module 6 — RGB Vegetation Condition Analysis
//!
//! Assesses visible vegetation condition from RGB imagery: VARI green
//! intensity, canopy RGB/HSL statistics, vigorous/moderate/severe condition
//! classes, chlorosis (yellowing) and necrosis (browning) shares, condition
//! zonation, and per-plot comparison.
//!
//! ### Plugin Contract
//!
//! | Item | Value |
//! |------|-------|
//! | Architecture | Pure Functional MVC Rust binary plugin (`plugins/vegetation_condition_analysis/`) |
//! | Interface | `plugin.yaml` |
//! | Entrypoint | `bin/main` built from `src/main.rs` (plus optional `src/bin/experiment.rs`) |
//! | CLI | `--healthcheck` or `--input <payload.yaml> --output <result.yaml>` |
//! | Execution | isolated subprocess via the Module 2 supervisor |
//! | Progress | `PROGRESS:` JSON/YAML stream + completion line on stdout; YAML result and GeoJSON/PNG artefacts on disk |
//!
//! Entrypoint:
//!
//! ```rust,ignore
//! fn main() -> ExitCode { /* --healthcheck | --input / --output */ }
//! ```
//!
//! **Status**: Implemented (`vegetation-condition-analysis`) with a 100% non-mutable
//! MVC architecture (`models`, `utils`, `domain`, `views`, `controllers`, external
//! `tests/`) and fixed arity (`<= 2` parameters): integrates directly with Module 4
//! (`rgb-vegetation-detection`) across `mask_source` modes (`auto`, `module4`, `file`),
//! computing VARI greenness, RGB/HSL colour statistics, 3-tier condition classes,
//! yellowing/browning tinted RGBA masks, grid zonation, and ranked plot summaries.
//!
//! ---
//!
//! ## Module 7 — Tree Detection & Counting Plugin
//!
//! Computer-vision plugin for detecting and counting individual trees or tree
//! crowns from aerial RGB imagery. Returns spatial locations, confidence
//! values, and density metrics.
//!
//! ### Plugin Contract
//!
//! | Item | Value |
//! |------|-------|
//! | Architecture | Rust binary plugin (`plugins/tree_detection/`); DeepForest RetinaNet through ONNX Runtime (`ort`) behind the `onnx` cargo feature (a `release-features` entry), no Python |
//! | Interface | `plugin.yaml` |
//! | Entrypoint | `bin/main` built from `src/main.rs` |
//! | CLI | `--healthcheck` \| `--input <payload.yaml> --output <result.yaml>` |
//! | Execution | isolated subprocess via the Module 2 supervisor: `payload.yaml` in → `result.yaml` out; inference runs in the same process |
//! | Progress | stdout `PROGRESS: {json}` lines parsed by Module 2 |
//!
//! Entrypoint:
//!
//! ```rust,ignore
//! fn main() -> ExitCode { /* --healthcheck | --input / --output */ }
//! ```
//!
//! **Status**: Implemented (`tree-detection-counting`) at `plugins/tree_detection/`:
//! all eight features in Rust, `deepforest` (pre-trained RetinaNet, optional
//! fine-tuned model as `.onnx`) and `stub` detectors, PNG overlay, unit and CLI
//! tests. `deepforest` needs a build with `--features onnx` and the exported
//! model `models/deepforest-tree.onnx`, declared as a plugin asset in
//! `plugin.yaml` (downloaded once from the Plugin Manager, loaded offline from
//! `AAP_PLUGIN_ASSETS_DIR`); without either only `stub` runs, and
//! `--healthcheck` reports `unhealthy`. `training/export_onnx.py` makes the
//! model from the PyTorch weights (Python is needed only there).
//!
//! ---
//!
//! ## Module 8 — RGB Land-Cover Classification Plugin
//!
//! Plugin for classifying visible land-cover types (vegetation, bare soil,
//! water, built areas) from RGB aerial imagery. Produces classified masks,
//! per-class statistics, and boundary vectors.
//!
//! ### Plugin Contract
//!
//! No platform-side Rust code — the core app reaches it only through Module 2.
//!
//! | Item | Value |
//! |------|-------|
//! | Architecture | Rust binary plugin (`plugins/rgb-landcover-classification/`): functional core in `src/lib.rs`, imperative shell in `src/main.rs`; DeepLabV3+ inference through ONNX Runtime (`ort`) behind the optional `onnx` cargo feature |
//! | Interface | `plugin.yaml` |
//! | Entrypoint | `bin/rgb-landcover-classification` built from `src/main.rs` |
//! | CLI | `--healthcheck` \| `--validate-parameters <yaml>` \| `--input <payload.yaml> --output <result.yaml>` |
//! | Execution | isolated subprocess via the Module 2 supervisor: `payload.yaml` in → `result.yaml` out |
//! | Progress | stdout `PROGRESS:{json}` lines parsed by Module 2 |
//!
//! Entrypoint:
//!
//! ```rust,ignore
//! fn main() -> ExitCode { /* --healthcheck | --validate-parameters | --input / --output */ }
//! ```
//!
//! **Status**: Implemented in Rust (tiled inference, AOI masking, GSD
//! resolution, per-class statistics, boundary vectors, per-plot analysis).
//! Model weights are not trained yet: the binary needs `.onnx` weights at
//! `weights_path` and a build with `--features onnx`, otherwise it writes a
//! structured failure and `--healthcheck` reports `unhealthy` with the
//! reason. `main.py`, `train.py` and `export_onnx.py` are the
//! earlier Python implementation and the training/ONNX-export tooling.
//!
//! ---
//!
//! ## Module 9 — Area & Plot Analytics
//!
//! Stores named plot boundaries and summarises analysis results within them:
//! plot definition (promote a Map Explorer AOI or import GeoJSON), geodesic
//! area/perimeter, per-plot analysis from an orthomosaic, plot statistics,
//! comparison, ranking and summaries. Requirements live in
//! `src/modules/module-09/REQUIREMENTS.md`; the official UI is the **Plots**
//! tab of the Module 3 sidebar (`src/modules/module-09/PlotAnalyticsPanel.tsx`).
//!
//! - [`modules::module_09`] — module index and the functional-style rules
//!   (NFR-9.1.6–9.1.7).
//! - `modules::module_09::plots` — plot table, GeoJSON polygon validation and
//!   geodesic metrics ([`modules::module_09::plots::insert_plot`]).
//! - `modules::module_09::indicators` — latest indicator value per
//!   (plot, plugin, indicator) ([`modules::module_09::indicators::save_indicators`]).
//! - `modules::module_09::ortho_analysis` — clip an orthomosaic per plot, run
//!   the plugin per slice, merge slice metrics with the pure
//!   [`modules::module_09::ortho_analysis::aggregate_slice_metrics`].
//! - `modules::module_09::existing_results` — reuse a stored run's
//!   `vegetation_mask` (`plugin_image_result`): clip it per plot (in the photo's
//!   frame for a turned flight photo) and count coverage, without a new plugin run.
//! - `modules::module_09::layer` — GeoJSON import tally and the plot map layer
//!   (popup with area, perimeter and latest indicators).
//! - `plot` — GeoJSON parser (`plot::parse_plots`) behind `import_plots_into_project`.
//! - `plot_api` — **deprecated** legacy contract; its functions return an error
//!   that names the replacement command.
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `create_plot` / `list_plots` / `get_plot_by_id` / `rename_plot` / `delete_plot` | Plot CRUD with area and perimeter computed on write |
//! | `import_plots_into_project` | Import a GeoJSON file of plots into a project; invalid features are skipped and reported |
//! | `save_plot_indicators` / `list_plot_indicators` | Persist and read per-plot plugin metrics |
//! | `publish_plots_layer` | Publish all plots of a project as one Map Explorer layer named `Plots — <project>` (popup includes latest indicators) |
//! | `sync_plots_layer` | Keep that layer in step with the plots: republished after an analysis, rename, delete or import, removed once no plot is left |
//! | `analyse_plots_from_ortho` | Analyse plots directly from an orthomosaic with georeferenced raster clipping and slicing |
//! | `list_matching_plugin_results` / `analyse_plots_from_existing_result` | List stored plugin runs with a vegetation mask overlapping the selected plots, then measure each plot on that mask and save its indicators |
//!
//! **Status**: Implemented. The **Plots** tab in the Module 3 sidebar covers
//! create-from-AOI, GeoJSON import, rename, delete, orthomosaic analysis,
//! statistics (count/mean/min/max/std-dev), ranking with a sort direction and
//! per-plugin indicators, plot summaries and the map layer, which follows
//! every analysis, rename, delete and import automatically. Plots can also be
//! measured on the vegetation mask of a stored run (Existing Results); runs
//! without that mask are not offered, since their whole-image metrics would
//! give every plot the same value (ISU-9.4).
//! The Plots tab is the only Module 9 UI: the former standalone "Area & Plot
//! Analytics" page and its drawing map were removed (ISU-9.1).
//!
//! ---
//!
//! ## Module 10 — Simple Temporal Change Analysis
//!
//! Compares two observation dates: before/after imagery, vegetation coverage
//! change, change magnitude, and the regions where vegetation appeared or
//! disappeared. Plugin measurements are reused instead of recomputed — the
//! coverage and masks published by Modules 4-6 win, with the built-in ExG rule
//! only as a fallback.
//!
//! - `modules::module_10::analysis` — pure 10.1-10.7 functions (periods,
//!   before/after, coverage change, land-cover and tree-count comparisons,
//!   magnitudes, significant areas).
//! - `modules::module_10::coverage` — ExG coverage from an image file.
//! - `modules::module_10::spatial_change` — mask diff, resampling, connected
//!   change regions and GeoJSON ([`modules::module_10::spatial_change::build_report`]).
//!   Masks are laid over each photo's unrotated box and turned by its camera
//!   heading; the diff samples both through that turn and skips cells outside
//!   either footprint.
//! - `modules::module_10::comparisons` — `temporal_comparison` history table.
//! - `modules::module_10::visualization` — 10.8 summary lines and payload.
//! - `modules::module_10::aggregator` — pure adapters extracting stored
//!   Module 2 / Module 5.1 / Module 7 / Module 8.1 / Module 9 plugin and plot
//!   metrics without recomputing upstream detections.
//! - `commands::temporal` — thin `#[tauri::command]` handlers dispatching
//!   heavy image work onto blocking worker threads.
//! - `plugin_manager::result_store` — `plugin_image_result` table written when a
//!   run is published, read here for coverage, land-cover, tree counts, and masks.
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `get_observation_periods` | Group a session's images per acquisition date (10.1) |
//! | `get_vegetation_change` | Compare the two latest periods of one session (10.2 + 10.3) |
//! | `compare_sessions` | Full cross-session comparison (10.1–10.8), integrating stored plugin/plot metrics and persisting history |
//! | `compare_project_timeline` | Sequential comparison across all active dated sessions of a project |
//! | `detect_change_areas` | Spatial gain/loss regions between two sessions, published as a Map Explorer layer (10.7 → 3.4) |
//! | `get_change_summary` | Stored comparisons for a project (Module 11 dashboard input) |
//! | `export_comparison_json` | Write a stored comparison to `map_storage/exports/` |
//! | `get_land_cover_changes` / `get_tree_count_changes` | Per-location comparisons supplied by Modules 3/4/7/8 |
//! | `get_change_magnitudes` / `get_significant_change_areas` | Magnitude and thresholded areas per location (10.6 / 10.7) |
//!
//! **Status**: Implemented end-to-end in Rust. Consumes real stored outputs
//! from Modules 1.4, 2, 5.1, 7, 8.1, and 9, publishes spatial change layers to
//! Module 3.4, and persists comparison records plus `TemporalChangeResult`
//! payloads for Module 11.5.
//!
//! ---
//!
//! ## Module 11 — Aerial Analytics Dashboard & Reporting
//!
//! Read-only presentation layer: it summarises what Modules 1, 4-6, 9 and 10
//! stored and never recomputes analysis.
//!
//! - `modules::module_11::dashboard` — project dashboard aggregates (sessions,
//!   images, plots and area, indicator aggregates, plugin usage, latest
//!   comparison) and flattened plugin result rows for the explorer. Image
//!   runs and plot runs are always counted apart (`imagePluginResults` /
//!   `plotPluginRuns`, per-plugin `images` / `plots`); `pluginResults` is
//!   their sum
//!   ([`modules::module_11::dashboard::build_project_dashboard`]).
//! - `modules::module_11::exports` — plugin-result CSV (grouped by execution),
//!   plots GeoJSON and a JSON dashboard snapshot, written to the Save As path
//!   or the OS Downloads folder (fallback `<map_storage>/exports/`). Each
//!   export is tracked as a `DashboardExport` background task, and every
//!   export command has a `preview_only` mode that returns the text instead.
//! - `modules::module_11::report` — self-contained printable HTML report
//!   ([`modules::module_11::report::write_report`]); its fixed wording comes from
//!   `modules::module_11::report_text` in the UI language (`en` default, `id`).
//!
//! ### Tauri Commands
//!
//! | Command | Description |
//! |---------|-------------|
//! | `get_project_dashboard` | Project summary, indicator aggregates, plugin usage, latest comparison |
//! | `list_dashboard_plugin_results` | Flattened plugin metrics for the result explorer |
//! | `export_dashboard_plot_csv` | Plot indicators as CSV |
//! | `export_dashboard_plots_geojson` | Plots as GeoJSON |
//! | `export_dashboard_json` | Dashboard plus explorer rows as JSON |
//! | `generate_dashboard_report` | Printable HTML report for a project, in the UI language (`lang`) |
//!
//! **Status**: Implemented. The Module 11 page follows the global project
//! switcher and shows summary cards, per-session statistics, indicator and
//! plugin charts, a plot comparison card, an interactive result explorer with
//! image preview and a link into the map gallery, and an export preview modal.
//! The page follows the app's UI language (English or Indonesian), and the
//! HTML report (which includes a plot map) is generated in the same language.
//! Figures are empty
//! when the underlying modules have no data (e.g. a project with a single
//! observation date produces no temporal comparison).

mod commands;
pub mod map_controller;
pub mod modules;
mod plot;
pub mod plugin_manager;
pub mod services;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use plugin_manager::executor::ActiveJobTracker;
use plugin_manager::registry::PluginRegistry;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tokio::sync::RwLock;

/// Shared application state injected into every Tauri command via `.manage()`.
#[derive(Clone)]
pub struct AppState {
    /// Discovered and installed analytical plugins (Role 2 — registry.rs).
    pub plugins: Arc<RwLock<PluginRegistry>>,
    /// Active and recently completed plugin jobs (Role 1 — executor.rs).
    pub jobs: Arc<RwLock<ActiveJobTracker>>,
    /// Optional path to `plugin_state.yaml` for state persistence.
    pub state_path: Option<std::path::PathBuf>,
    /// SQLite connection shared across commands that need persistence
    /// (currently: Flight Session Management, Module 1.4).
    ///
    /// Persisted at `<app-data-dir>/aerial.db` (overridable via `AAP_DB_PATH`).
    /// Moved from the temporary working-directory placeholder (`./aerial.db`)
    /// to an absolute OS-standard path so library cleanup sweeps and data
    /// access remain stable regardless of the process launch directory.
    pub db: Arc<Mutex<rusqlite::Connection>>,
    /// App-owned root of imported images, decided once at startup.
    ///
    /// Imported files are **copied** below it, so a stored image survives the
    /// user moving or deleting the folder it came from. Override with the
    /// `AAP_LIBRARY_ROOT` environment variable; otherwise this is
    /// `<app-data-dir>/library`. See
    /// `modules::module_01::import_io::session_images_dir` for the layout.
    pub library_root: Arc<PathBuf>,
}

// Learn more about Tauri commands at
// https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

pub mod models;
pub mod plot_api;

/// Discovers and registers plugins from a specified directory, restoring persisted state if present.
pub fn init_plugin_registry_from_dir(dir: &std::path::Path) -> PluginRegistry {
    let mut registry = PluginRegistry::new();
    if let Ok(bundles) = plugin_manager::registry::discover_plugins(dir) {
        for bundle in bundles {
            registry.register(bundle);
        }
    }

    let state_file = dir.join("plugin_state.yaml");
    if let Ok(store) = plugin_manager::lifecycle::load_plugin_state(&state_file) {
        plugin_manager::lifecycle::apply_state_to_registry(&mut registry, &store);
    }

    registry
}

/// Discovers the built-in plugins and the user's installed plugins, then
/// restores `plugin_state.yaml` from the user folder.
///
/// With no built-in folder (a release build) every plugin in `user` is a user
/// plugin. A `builtin` record in the state whose id no built-in plugin uses is
/// rewritten as `user` and saved, so its `.zip` can be installed and removed
/// ([`plugin_manager::registry::roots::release_stale_builtin_records`]).
/// With a built-in folder that is the user folder itself, this is
/// [`init_plugin_registry_from_dir`] on `user`. See
/// [`plugin_manager::registry::roots`] for where the two folders are.
pub fn init_plugin_registry_from_roots(
    builtin: Option<&std::path::Path>,
    user: &std::path::Path,
) -> PluginRegistry {
    if builtin.is_some_and(|dir| same_dir(dir, user)) {
        return init_plugin_registry_from_dir(user);
    }
    let discover =
        |dir: &std::path::Path| plugin_manager::registry::discover_plugins(dir).unwrap_or_default();
    let builtin_bundles = builtin.map(discover).unwrap_or_default();
    let (bundles, warnings) =
        plugin_manager::registry::roots::merge_root_bundles(builtin_bundles, discover(user), true);
    for warning in warnings {
        eprintln!("{warning}");
    }
    let builtin_ids: std::collections::HashSet<&str> = bundles
        .iter()
        .filter(|bundle| bundle.source == "builtin")
        .map(|bundle| bundle.manifest.metadata.id.as_str())
        .collect();
    let state_file = user.join(plugin_manager::registry::roots::STATE_FILE);
    let store = plugin_manager::lifecycle::load_plugin_state(&state_file)
        .ok()
        .map(|store| {
            match plugin_manager::registry::roots::release_stale_builtin_records(
                &store,
                &builtin_ids,
            ) {
                Some(released) => {
                    if let Err(err) =
                        plugin_manager::lifecycle::save_plugin_state(&state_file, &released)
                    {
                        eprintln!("warning: cannot save the released plugin state: {err}");
                    }
                    released
                }
                None => store,
            }
        });
    let mut registry = PluginRegistry::new();
    for bundle in bundles {
        registry.register(bundle);
    }
    if let Some(store) = store {
        plugin_manager::lifecycle::apply_state_to_registry(&mut registry, &store);
    }
    registry
}

/// Whether two paths name the same folder (compared after canonicalising).
fn same_dir(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Decides the built-in and user plugin folders at startup, creates the user
/// folder, copies a legacy `plugin_state.yaml` into it once, and records the
/// built-in folder for later rescans.
fn resolve_plugin_roots(
    app: &tauri::App,
    app_data: &std::path::Path,
) -> plugin_manager::registry::roots::PluginRoots {
    use plugin_manager::registry::roots;
    let dev_repo = cfg!(debug_assertions)
        .then(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins"));
    let candidates = roots::RootCandidates {
        dev_repo,
        resource: app
            .path()
            .resource_dir()
            .ok()
            .map(|dir| dir.join("plugins")),
        // Only a debug build looks for a `plugins/` folder near the working
        // directory: a release build must not pick up whatever folder of that
        // name happens to sit where the user started it.
        legacy: if cfg!(debug_assertions) {
            ["plugins", "../plugins", "../../plugins"]
                .iter()
                .map(PathBuf::from)
                .collect()
        } else {
            Vec::new()
        },
        user: app_data.join("plugins"),
    };
    let mut plugin_roots = roots::plan_plugin_roots(&candidates, std::path::Path::is_dir);
    // Absolute, so spawned plugins never resolve against a changed cwd.
    plugin_roots.builtin = plugin_roots
        .builtin
        .map(|dir| dir.canonicalize().unwrap_or(dir));
    if let Err(err) = std::fs::create_dir_all(&plugin_roots.user) {
        eprintln!(
            "warning: cannot create the plugin folder {:?}: {err}",
            plugin_roots.user
        );
    }
    if let Some((from, to)) = roots::plan_state_migration(&plugin_roots, std::path::Path::is_file) {
        match std::fs::copy(&from, &to) {
            Ok(_) => eprintln!("info: copied plugin state from {from:?} to {to:?}"),
            Err(err) => eprintln!("warning: cannot copy plugin state from {from:?}: {err}"),
        }
    }
    match &plugin_roots.builtin {
        Some(dir) => eprintln!("info: built-in plugins from {dir:?}"),
        // Normal for a release build, which ships without plugins.
        None => {
            eprintln!("info: no built-in plugins; plugins are installed from the Plugin Manager")
        }
    }
    roots::init_builtin_plugins_dir(plugin_roots.builtin.clone());
    plugin_roots
}

/// Bootstraps discovery across candidate directory locations at application startup.
pub fn init_plugin_registry() -> PluginRegistry {
    let candidate_dirs = [
        std::path::PathBuf::from("plugins"),
        std::path::PathBuf::from("../plugins"),
        std::path::PathBuf::from("../../plugins"),
    ];

    for dir in &candidate_dirs {
        if dir.is_dir() {
            return init_plugin_registry_from_dir(dir);
        }
    }

    PluginRegistry::new()
}

/// Makes `path` absolute without requiring it to exist yet.
fn absolute_path(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|err| format!("cannot determine the current working directory: {err}"))
    }
}

/// Where the app's SQLite database lives this start, as a decision the
/// caller still acts on (creating parents, copying a legacy file, opening).
#[derive(Debug)]
enum DbLocation {
    /// `AAP_DB_PATH` was set — an absolute path. It wins over everything.
    Override(PathBuf),
    /// `<app-data-dir>/aerial.db` exists: it stays the database. A legacy
    /// working-directory file (if any) is older state and is ignored.
    Resident(PathBuf),
    /// Fresh install target; no database file anywhere yet.
    Fresh(PathBuf),
    /// The target does not exist but the working directory still holds the
    /// pre-M1-placeholder `./aerial.db`: copy it (never move it) so the
    /// session history survives the migration to the app-data directory.
    Adopted {
        /// Where the database will live from now on.
        target: PathBuf,
        /// The legacy file the user data is copied from.
        legacy: PathBuf,
    },
}

/// Decides the database location, keeping the copy policy behind a pure fn.
///
/// Rules, in order: an explicit `AAP_DB_PATH` env override wins; then an
/// existing database at the app-data location wins; then a legacy
/// `./aerial.db` in the working directory is adopted by copying; otherwise
/// the app-data location starts fresh. On [`DbLocation::Adopted`] both paths
/// are returned so the caller can log and copy explicitly.
fn plan_db_location(
    cwd: &std::path::Path,
    app_data: &std::path::Path,
    env: Option<PathBuf>,
) -> DbLocation {
    if let Some(override_path) = env {
        return DbLocation::Override(override_path);
    }
    let target = app_data.join("aerial.db");
    let legacy = cwd.join("aerial.db");
    if target.is_file() {
        return DbLocation::Resident(target);
    }
    if legacy.is_file() {
        return DbLocation::Adopted { target, legacy };
    }
    DbLocation::Fresh(target)
}

/// Opens the database and returns the filename or URI for other connections.
fn open_app_database(path: PathBuf) -> Result<(PathBuf, rusqlite::Connection), String> {
    let parent = path.parent().filter(|parent| {
        !parent.as_os_str().is_empty() && !path.as_os_str().as_encoded_bytes().starts_with(b"file:")
    });
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create '{}': {err}", parent.display()))?;
    }
    let open = |path: &std::path::Path| {
        rusqlite::Connection::open(path)
            .map_err(|err| format!("failed to open '{}': {err}", path.display()))
    };
    let conn = open(&path)?;
    // SQLite reports an empty filename for ephemeral databases, including
    // private memory URIs. Give the app's two connections a common URI.
    if conn.path() == Some("") {
        let uri = PathBuf::from(format!(
            "file:aap-{}?mode=memory&cache=shared",
            uuid::Uuid::new_v4()
        ));
        let conn = open(&uri)?;
        Ok((uri, conn))
    } else {
        Ok((path, conn))
    }
}

/// Copies a legacy database from the working directory into the app-data
/// target, creating the target's parent directory if it does not exist yet.
///
/// Returns `true` if the copy succeeded, `false` otherwise.
fn adopt_legacy_db(target: &std::path::Path, legacy: &std::path::Path) -> bool {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                eprintln!(
                    "warning: could not create the app-data directory for 'aerial.db': {err}"
                );
                return false;
            }
        }
    }
    // Copy, never move: if the copy fails mid-way, the user
    // must be able to retry by hand. Logs carry names only.
    match std::fs::copy(legacy, target) {
        Ok(_) => {
            eprintln!(
                "info: copied the legacy database 'aerial.db' found in the working directory into the app-data directory"
            );
            true
        }
        Err(err) => {
            eprintln!(
                "warning: could not copy the legacy database 'aerial.db'; starting with an empty database in the app-data directory: {err}"
            );
            false
        }
    }
}

/// One background library sweep: read the database, then clean the library.
///
/// Extracted from the startup closure so the e2e tests can exercise the exact
/// same path. `min_age` is [`modules::module_01::import_io::ORPHAN_MIN_AGE`]
/// in production and `Duration::ZERO` in tests; `0` in the count means the
/// sweep was skipped (no image rows) and nothing was trashed.
pub(crate) fn run_library_sweep(
    db: &std::sync::Mutex<rusqlite::Connection>,
    root: &std::path::Path,
    min_age: std::time::Duration,
) -> usize {
    use modules::module_01::{flight_session, import_io};
    let (referenced, known_scopes) = match db.lock() {
        Ok(conn) => {
            let paths = match flight_session::all_image_paths(&conn) {
                Ok(paths) => paths,
                Err(err) => {
                    eprintln!("warning: skipped the library sweep: {err}");
                    return 0;
                }
            };
            let scopes = match flight_session::known_session_scopes(&conn) {
                Ok(scopes) => scopes,
                Err(err) => {
                    eprintln!("warning: skipped the library sweep: {err}");
                    return 0;
                }
            };
            (paths, scopes)
        }
        Err(err) => {
            eprintln!("warning: skipped the library sweep: {err}");
            return 0;
        }
    };
    import_io::cleanup_orphaned_copies_older_than(&referenced, &known_scopes, root, min_age)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // Resolved here, not in the command, so every import in this
            // process writes below the same root. There is no silent cwd
            // fallback: an import that later cannot be found again is worse
            // than a startup error naming the real problem.
            let app_data = app
                .path()
                .app_data_dir()
                .map_err(|err| format!("cannot resolve the app-data directory: {err}"))?;
            modules::module_03::storage_utils::init_storage_root(app_data.join("map_storage"));
            // Plugin runs are written here, not to the OS temp folder, so the
            // artifact paths stored with published results survive a reboot.
            plugin_manager::executor::init_job_root(app_data.join("plugin_runs"));
            let plugin_roots = resolve_plugin_roots(app, &app_data);
            // Downloaded model weights and other plugin assets; never inside
            // a plugin's own folder, which may be read-only.
            plugin_manager::assets::init_asset_root(app_data.join("plugin_assets"));

            // Penguncian single instance aplikasi pada <app-data-dir>/map_storage/.app.lock
            let is_primary_instance = match map_controller::ortho_source::instance_lock::acquire_global_instance_lock() {
                Ok(()) => true,
                Err(e) => {
                    // Instansi sekunder: TIDAK BOLEH menjalankan cleanup atau rekonsiliasi agar tidak mengganggu instansi primer
                    eprintln!(
                        "[WARN] Instansi aplikasi lain terdeteksi aktif ({:?}). Mode sekunder: melewati cleanup_stale_import_jobs dan reconcile_storage_layers.",
                        e
                    );
                    false
                }
            };
            // Absolute, never `aerial.db` in whatever directory the process
            // was started from. A relative database plus a sweep that deletes
            // unreferenced files is how the library gets wiped.
            let cwd = std::env::current_dir()
                .map_err(|err| format!("cannot determine the current working directory: {err}"))?;
            let db_path = match plan_db_location(
                &cwd,
                &app_data,
                std::env::var_os("AAP_DB_PATH").map(PathBuf::from),
            ) {
                DbLocation::Override(path) => path,
                DbLocation::Resident(path) => path,
                DbLocation::Fresh(path) => path,
                DbLocation::Adopted { target, legacy } => {
                    adopt_legacy_db(&target, &legacy);
                    target
                }
            };
            let (db_path, db_conn) = open_app_database(db_path)?;
            eprintln!("info: database opened at '{}'", db_path.display());
            // A schema that cannot be initialised must not stop the desktop
            // app from opening: Modules 2-11 do not need it.
            if let Err(err) = modules::module_01::init_schema(&db_conn) {
                eprintln!("warning: could not initialize the session/image schema: {err}");
            }
            if let Err(err) =
                modules::module_01::drone_profile_store::migrate_drone_profile_schema(&db_conn)
            {
                eprintln!("warning: could not initialize the drone profile schema: {err}");
            }
            if let Err(err) = modules::module_09::migrate_plot_schema(&db_conn) {
                eprintln!("warning: could not initialize the plot schema: {err}");
            }
            if let Err(err) = modules::module_09::indicators::migrate_indicator_schema(&db_conn) {
                eprintln!("warning: could not initialize the plot indicator schema: {err}");
            }
            if let Err(err) =
                modules::module_10::comparisons::migrate_comparison_schema(&db_conn)
            {
                eprintln!("warning: could not initialize the temporal comparison schema: {err}");
            }
            if let Err(err) =
                plugin_manager::result_store::migrate_result_schema(&db_conn)
            {
                eprintln!("warning: could not initialize the plugin result schema: {err}");
            }
            match modules::module_03::db_io::init_orm_db(&db_path) {
                Ok(orm_db) => {
                    let migrate_result = orm_db
                        .lock()
                        .map_err(|e| format!("failed to lock module 03 orm db: {e}"))
                        .and_then(|mut orm_conn| {
                            modules::module_03::migrate_map_schema(&mut orm_conn)
                                .map_err(|e| e.to_string())
                        });
                    if let Err(err) = migrate_result {
                        eprintln!("warning: could not initialize the map schema: {err}");
                    } else {
                        eprintln!("info: module 03 map schema initialized successfully (Diesel ORM)");
                    }
                }
                Err(err) => {
                    eprintln!("warning: could not initialize module 03 ORM database: {err}");
                }
            }
            let library_root = match std::env::var_os("AAP_LIBRARY_ROOT") {
                Some(value) => absolute_path(PathBuf::from(value))?,
                None => app_data.join("library"),
            };
            let db = Arc::new(Mutex::new(db_conn));
            if is_primary_instance {
                if let Err(e) = map_controller::ortho_source::job_manager::cleanup_stale_import_jobs() {
                    eprintln!("[WARN] cleanup_stale_import_jobs error: {}", e);
                }
                if let Err(e) = map_controller::ortho_source::store::reconcile_storage_layers() {
                    eprintln!("[WARN] reconcile_storage_layers error: {}", e);
                }
            }
            let library_root = Arc::new(library_root);
            // Stale, unreferenced plugin run folders (including those written
            // to the OS temp folder before runs moved to app data) are removed
            // off the startup path.
            let runs_db = Arc::clone(&db);
            let run_roots = vec![app_data.join("plugin_runs"), std::env::temp_dir()];
            std::thread::spawn(move || {
                let removed = plugin_manager::executor::sweep_stale_job_dirs(
                    &runs_db,
                    &run_roots,
                    plugin_manager::executor::JOB_RETENTION,
                );
                if removed > 0 {
                    eprintln!("info: removed {removed} stale plugin run folder(s)");
                }
            });
            // Rows imported before GSD was stored get it from their library
            // copy, off the startup path.
            // The heading backfill runs after it on the same thread, so the
            // library is never read by both at once.
            let gsd_db = Arc::clone(&db);
            std::thread::spawn(move || {
                let filled = modules::module_01::gsd_backfill::backfill_gsd(&gsd_db);
                if filled > 0 {
                    eprintln!("info: estimated GSD for {filled} existing image(s)");
                }
                let headed = modules::module_01::heading_backfill::backfill_heading(&gsd_db);
                if headed > 0 {
                    eprintln!("info: read the camera heading of {headed} existing image(s)");
                }
            });
            let sweep_db = Arc::clone(&db);
            let sweep_root = Arc::clone(&library_root);

            let state_path = plugin_roots.state_file();
            let registry = init_plugin_registry_from_roots(
                plugin_roots.builtin.as_deref(),
                &plugin_roots.user,
            );

            app.manage(services::background_tasks::BackgroundTasks::default());
            app.manage(modules::module_01::orm::SessionStore::new(db_path));
            app.manage(AppState {
                plugins: Arc::new(RwLock::new(registry)),
                jobs: Arc::new(RwLock::new(ActiveJobTracker::new())),
                state_path: Some(state_path),
                db,
                library_root,
            });
            // Off the startup path, and the database lock is dropped before
            // the walk: a large library must not delay launch or stall
            // session commands. The sweep only touches the app's own
            // `projects/.../images` layout for sessions that exist in SQLite,
            // moves orphans to `.trash/` instead of deleting them, and skips
            // itself when the database has no image rows.
            std::thread::spawn(move || {
                let trashed = run_library_sweep(
                    &sweep_db,
                    &sweep_root,
                    modules::module_01::import_io::ORPHAN_MIN_AGE,
                );
                if trashed > 0 {
                    eprintln!("info: moved {trashed} orphaned image copies to .trash");
                }
            });
            // Images imported before the app last closed may still be waiting
            // for a blur score; scoring resumes as a background task. Only the
            // primary instance resumes at startup, so a second process does
            // not redo the same backlog. Scoring started by an import is not
            // limited this way: two instances importing at once can decode the
            // same frame twice, which only wastes work (the stored score is
            // identical) and is preferable to leaving the images unscored.
            if is_primary_instance {
                commands::background_tasks::resume_pending_blur_tasks(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            // Background tasks
            commands::background_tasks::list_background_tasks,
            commands::background_tasks::cancel_background_task,
            commands::background_tasks::retry_blur_task,
            commands::background_tasks::clear_finished_background_tasks,
            // Role 1 — Subprocess Supervisor & Isolation Engineer
            commands::plugins::start_plugin_job,
            commands::plugins::abort_plugin_job,
            commands::plugins::get_job_status,
            commands::plugins::get_job_result,
            // Role 2 — Plugin Lifecycle & Package Manager (Discovery & Registry)
            commands::plugins::get_installed_plugins,
            commands::plugins::reload_plugins,
            commands::plugins::get_plugin_details,
            commands::plugins::query_compatible_plugins,
            commands::plugins::check_plugin_health,
            commands::plugins::get_plugin_assets,
            commands::plugins::download_plugin_assets,
            commands::plugins::set_plugin_status,
            commands::plugin_batch::set_plugins_status,
            commands::plugin_batch::start_plugin_batch,
            commands::plugins::install_plugin,
            commands::plugins::remove_plugin,
            commands::plugins::update_plugin_config,
            // Module 3 — Geometry & Measurement
            map_controller::geometry::commands::measure_distance,
            map_controller::geometry::commands::measure_area,
            map_controller::geometry::commands::measure_perimeter,
            // Module 3 — AOI
            map_controller::aoi::commands::save_new_aoi_cmd,
            map_controller::aoi::commands::save_aoi,
            map_controller::aoi::commands::get_saved_aois,
            map_controller::aoi::commands::delete_saved_aoi,
            // Module 3 — Layer Management
            map_controller::layers::commands::get_saved_layers,
            // Module 3 — Annotation
            map_controller::annotations::commands::create_annotation_cmd,
            map_controller::annotations::commands::get_saved_annotations,
            map_controller::annotations::commands::get_annotation_by_id,
            map_controller::annotations::commands::update_annotation_cmd,
            map_controller::annotations::commands::delete_annotation_cmd,
            // Module 3 — Spatial Results
            map_controller::sp_result::commands::save_spatial_result,
            commands::aoi_analysis::prepare_aoi_ortho_clip,
            commands::publish::publish_plugin_run,
            commands::plots::create_plot,
            commands::plots::list_plots,
            commands::plots::get_plot_by_id,
            commands::plots::rename_plot,
            commands::plots::delete_plot,
            commands::plots::import_plots_into_project,
            commands::plots::save_plot_indicators,
            commands::plots::list_plot_indicators,
            commands::plots::publish_plots_layer,
            commands::plots::sync_plots_layer,
            commands::plots::analyse_plots_from_ortho,
            commands::plots::list_matching_plugin_results,
            commands::plots::analyse_plots_from_existing_result,
            commands::dashboard::get_project_dashboard,
            commands::dashboard::list_dashboard_plugin_results,
            commands::dashboard::export_dashboard_plot_csv,
            commands::dashboard::export_dashboard_plots_geojson,
            commands::dashboard::export_dashboard_json,
            commands::dashboard::generate_dashboard_report,
            map_controller::sp_result::commands::get_saved_spatial_results,
            map_controller::sp_result::commands::get_saved_spatial_results_summary,
            map_controller::sp_result::commands::get_saved_spatial_result,
            map_controller::sp_result::commands::update_saved_spatial_result,
            map_controller::sp_result::commands::count_spatial_result_dependents,
            map_controller::sp_result::commands::delete_saved_spatial_result,
            map_controller::sp_result::commands::check_spatial_result_manual_edits,
            // Module 3 — Ortho & Raster Images
            map_controller::ortho_source::commands::list_ortho_images,
            map_controller::ortho_source::commands::get_ortho_image,
            map_controller::ortho_source::commands::update_ortho_image,
            map_controller::ortho_source::commands::get_ortho_cascade_summary,
            map_controller::ortho_source::commands::delete_ortho_image,
            map_controller::ortho_source::commands::start_import_ortho_job,
            map_controller::ortho_source::commands::cancel_import_job,
            map_controller::ortho_source::commands::get_import_job_status,
            map_controller::ortho_source::commands::get_instance_status,
            map_controller::ortho_source::commands::inspect_geotiff_header,
            // Module 3 — Photos
            map_controller::photos::commands::get_photos,
            // Module 3 — Storage Root
            map_controller::ortho_source::commands::get_storage_root_path,
            // Flight session
            commands::session::create_session,
            commands::session::get_session,
            commands::session::get_sessions_by_project,
            commands::session::update_session_name,
            commands::session::update_session_status,
            commands::session::get_images_by_session,
            commands::session::get_image_metadata,
            // Module 1 — Drone metadata profiles
            commands::drone_profiles::list_drone_profiles,
            commands::drone_profiles::save_drone_profile,
            commands::drone_profiles::delete_drone_profile,
            commands::drone_profiles::get_image_raw_tags,
            commands::drone_profiles::list_session_drones,
            commands::drone_profiles::build_drone_prompt,
            commands::drone_profiles::build_drone_feedback,
            commands::drone_profiles::preview_drone_recipe,
            commands::drone_profiles::apply_drone_profiles_to_session,
            commands::drone_profiles::build_drone_contribution,
            commands::drone_profiles::queue_drone_contribution,
            commands::drone_profiles::list_drone_contributions,
            commands::drone_profiles::delete_drone_contribution,
            commands::session::assign_image_to_session,
            commands::session::recalculate_session_date_range,
            commands::session::delete_session,
            commands::session::delete_image,
            commands::session::move_image_to_session,
            commands::session::copy_image_to_session,
            // Image import & preview
            commands::import::import_images,
            commands::import::get_analysis_input,
            commands::image_preview::preview_image,
            commands::image_preview::thumbnail_image,
            commands::image_preview::thumbnail_source_image,
            // Project management
            commands::project::create_project,
            commands::project::get_project,
            commands::project::list_projects,
            commands::project::update_project,
            commands::project::delete_project,
            commands::project::count_images_by_project,
            commands::project::get_duplicate_matches,
            commands::project::get_project_image_stats,
            // Temporal change analysis (Module 10)
            commands::temporal::get_observation_periods,
            commands::temporal::get_vegetation_change,
            commands::temporal::get_land_cover_changes,
            commands::temporal::get_tree_count_changes,
            commands::temporal::get_change_magnitudes,
            commands::temporal::get_significant_change_areas,
            commands::temporal::compare_sessions,
            commands::temporal::compare_project_timeline,
            commands::temporal::get_change_summary,
            commands::temporal::export_comparison_json,
            commands::temporal::detect_change_areas,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::{adopt_legacy_db, plan_db_location, DbLocation};

    #[test]
    fn test_init_plugin_registry_from_dir() {
        let temp_dir = tempfile::tempdir().unwrap();
        let plugin_dir = temp_dir.path().join("my-test-plugin");
        std::fs::create_dir_all(&plugin_dir).unwrap();

        std::fs::write(
            plugin_dir.join("plugin.yaml"),
            r#"manifest_version: 1
metadata:
  id: "my-test-plugin"
  name: "My Plugin"
  version: "1.0.0"
  description: "Desc"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters: []
inputs:
  granularity: "single_image"
  supported_mime_types:
    - "image/jpeg"
outputs:
  metrics: []
"#,
        )
        .unwrap();

        let registry = init_plugin_registry_from_dir(temp_dir.path());
        assert_eq!(registry.get_summaries().len(), 1);
        assert_eq!(registry.get_summaries()[0].id, "my-test-plugin");
    }

    #[test]
    fn test_init_plugin_registry_discovers_builtin_plugins() {
        let registry = init_plugin_registry();
        for expected_id in [
            "template-analysis-plugin",
            "rgb-vegetation-detection",
            "vegetation-coverage-analytics",
            "vegetation-condition-analysis",
            "tree-detection-counting",
            "rgb-landcover-classification",
        ] {
            assert!(
                registry.plugins.contains_key(expected_id),
                "Built-in plugin '{expected_id}' should be discovered on startup"
            );
        }
    }

    #[test]
    fn test_init_plugin_registry_from_dir_restores_persisted_enabled_and_health_state() {
        let temp_dir = tempfile::tempdir().unwrap();
        let plugin_dir = temp_dir.path().join("my-test-plugin");
        std::fs::create_dir_all(&plugin_dir).unwrap();

        std::fs::write(
            plugin_dir.join("plugin.yaml"),
            r#"manifest_version: 1
metadata:
  id: "my-test-plugin"
  name: "My Plugin"
  version: "1.0.0"
  description: "Desc"
runtime:
  type: "python"
  entrypoint: "main.py"
parameters:
  - name: "p1"
    label: "P1"
    type: "number"
    default: 1
inputs:
  granularity: "single_image"
  supported_mime_types:
    - "image/jpeg"
outputs:
  metrics: []
"#,
        )
        .unwrap();

        // Write persisted plugin state where my-test-plugin is disabled and unhealthy
        let state_yaml = r#"schema_version: 1
updated_at: "2026-10-20T10:00:00Z"
plugins:
  my-test-plugin:
    version: "1.0.0"
    source: builtin
    enabled: false
    installed_at: "2026-10-20T09:00:00Z"
    last_healthcheck:
      status: unhealthy
      checked_at: "2026-10-20T09:30:00Z"
      message: "Missing dependencies"
    custom_parameters: {}
    stats:
      execution_count: 0
      last_executed_at: null
"#;
        std::fs::write(temp_dir.path().join("plugin_state.yaml"), state_yaml).unwrap();

        let registry = init_plugin_registry_from_dir(temp_dir.path());
        let details = registry
            .get_details("my-test-plugin")
            .expect("plugin should be registered");
        assert!(
            !details.enabled,
            "Persisted enabled: false must be restored on startup"
        );

        let summaries = registry.get_summaries();
        assert_eq!(summaries.len(), 1);
        assert!(!summaries[0].enabled);
        assert_eq!(summaries[0].health_status, "unhealthy");
    }

    /// The team decision review called for a test-backed copy policy: an
    /// existing `./aerial.db` must survive the move to the app-data
    /// directory, and the app-data file must never be clobbered.
    #[test]
    fn legacy_db_is_copied_when_target_missing() {
        let root = tempfile::tempdir().expect("root");
        let cwd = root.path().join("cwd");
        let app_data = root.path().join("app-data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&app_data).expect("app data");
        std::fs::write(cwd.join("aerial.db"), b"history").expect("legacy db");

        match plan_db_location(&cwd, &app_data, None) {
            DbLocation::Adopted { target, legacy } => {
                assert_eq!(target, app_data.join("aerial.db"));
                assert_eq!(legacy, cwd.join("aerial.db"));
                assert!(adopt_legacy_db(&target, &legacy));
                assert_eq!(std::fs::read(&target).expect("read target"), b"history");
            }
            other => panic!("expected an adopted legacy database, got {other:?}"),
        }
    }

    /// On a first launch, the app-data directory does not exist on disk yet.
    /// `adopt_legacy_db` must ensure the parent directory is created before
    /// copying so the legacy history is not lost.
    #[test]
    fn legacy_db_is_adopted_when_app_data_does_not_exist_beforehand() {
        let root = tempfile::tempdir().expect("root");
        let cwd = root.path().join("cwd");
        let app_data = root.path().join("app-data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::write(cwd.join("aerial.db"), b"history").expect("legacy db");

        assert!(!app_data.exists(), "app_data dir must not exist beforehand");

        match plan_db_location(&cwd, &app_data, None) {
            DbLocation::Adopted { target, legacy } => {
                assert_eq!(target, app_data.join("aerial.db"));
                assert_eq!(legacy, cwd.join("aerial.db"));
                assert!(adopt_legacy_db(&target, &legacy));
                assert!(target.is_file(), "target database was copied successfully");
                assert_eq!(std::fs::read(&target).expect("read target"), b"history");
                assert_eq!(
                    std::fs::read(&legacy).expect("legacy file preserved"),
                    b"history"
                );
            }
            other => panic!("expected an adopted legacy database, got {other:?}"),
        }
    }

    #[test]
    fn existing_target_is_never_overwritten() {
        let root = tempfile::tempdir().expect("root");
        let cwd = root.path().join("cwd");
        let app_data = root.path().join("app-data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&app_data).expect("app data");
        std::fs::write(cwd.join("aerial.db"), b"legacy").expect("legacy db");
        std::fs::write(app_data.join("aerial.db"), b"current").expect("resident db");

        match plan_db_location(&cwd, &app_data, None) {
            DbLocation::Resident(path) => assert_eq!(path, app_data.join("aerial.db")),
            other => panic!("expected the resident database to win, got {other:?}"),
        }
        assert_eq!(
            std::fs::read(cwd.join("aerial.db")).expect("legacy untouched"),
            b"legacy"
        );
        assert_eq!(
            std::fs::read(app_data.join("aerial.db")).expect("resident untouched"),
            b"current"
        );
    }

    #[test]
    fn env_override_wins() {
        let root = tempfile::tempdir().expect("root");
        let cwd = root.path().join("cwd");
        let app_data = root.path().join("app-data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&app_data).expect("app data");
        let custom = root.path().join("custom").join("main.db");
        std::fs::write(cwd.join("aerial.db"), b"legacy").expect("legacy db");
        std::fs::write(app_data.join("aerial.db"), b"resident").expect("resident db");

        match plan_db_location(&cwd, &app_data, Some(custom.clone())) {
            DbLocation::Override(path) => assert_eq!(path, custom),
            other => panic!("expected the env override to win, got {other:?}"),
        }
    }

    #[test]
    fn fresh_install_is_the_app_data_location() {
        let root = tempfile::tempdir().expect("root");
        let cwd = root.path().join("cwd");
        let app_data = root.path().join("app-data");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&app_data).expect("app data");

        match plan_db_location(&cwd, &app_data, None) {
            DbLocation::Fresh(path) => assert_eq!(path, app_data.join("aerial.db")),
            other => panic!("expected a fresh install, got {other:?}"),
        }
    }
}
