//! # Batch Plugin Execution (Project / Session / Image)
//!
//! Coordinates multi-plugin batch analysis across a project, a single flight
//! session, or a single image, reporting live progress through
//! [`BackgroundTasks`] (`TaskKind::PluginBatch`), storing per-image metrics in
//! SQLite `plugin_image_result`, and publishing per-image deterministic spatial
//! layers to Module 3.
//!
//! ## Purity Boundary
//!
//! - **Pure Core**: `is_dng_image`, `is_standalone_dng`,
//!   `is_analysable_rgb_frame`, `mime_type_for_image`, `file_name_for_path`,
//!   `select_batch_plugins`, [`plan_batch_work`], `batch_layer_name`,
//!   `advance_batch_progress`, and `resolve_batch_final_state` perform zero
//!   I/O, locking, or clock access.
//! - **Imperative Shell**: `prepare_plugin_batch`, `run_planned_batch`, and
//!   `run_plugin_batch_impl` read SQLite and plugin registry state, run
//!   isolated plugin subprocesses sequentially via `executor::run_job_and_wait`,
//!   and publish outputs via `commands::publish::publish_plugin_run_with_target`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::commands::publish::{publish_plugin_run_with_target, MapPersistTarget};
use crate::models::background_task::{TaskKind, TaskSnapshot, TaskState};
use crate::models::photo_frame::PhotoFrame;
use crate::models::Image;
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::batch_dependencies::{
    evaluate_batch_dependencies, load_verified_stored_artifacts, resolve_chained_parameters,
    sort_plugins_by_dependencies, BatchDependencyIssueKind, BatchPreflightReport, ChainResolution,
    VerifiedArtifactRef,
};
use crate::plugin_manager::error::{CommandError, PluginError};
use crate::plugin_manager::executor::{self, StartJobRequestDto};
use crate::plugin_manager::models::{PluginArtifactConsumption, VerifiedArtifactDto};
use crate::plugin_manager::registry::PluginRegistry;
use crate::plugin_manager::result_store::ResultStore;
use crate::services::background_tasks::BackgroundTasks;

// ---------------------------------------------------------------------------
// Public IPC & Planning Types
// ---------------------------------------------------------------------------

/// Target granularity for a batch plugin execution request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchTargetScope {
    /// Every analysable image of a project.
    Project {
        /// Project id.
        project_id: Uuid,
    },
    /// Every analysable image of a session.
    Session {
        /// Session id.
        session_id: Uuid,
    },
    /// One image.
    Image {
        /// Image id.
        image_id: Uuid,
    },
}

/// Request payload accepted by `start_plugin_batch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartPluginBatchRequest {
    /// Which images the batch covers.
    pub scope: BatchTargetScope,
    /// Optional subset of enabled plugin IDs. When `None` or empty, all enabled
    /// plugins in the registry are selected.
    #[serde(default)]
    pub plugin_ids: Option<Vec<String>>,
}

/// One flight session and its stored images fed into [`plan_batch_work`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedSessionImages {
    /// Owning flight session id.
    pub session_id: Uuid,
    /// Session name.
    pub session_name: String,
    /// Images of the session.
    pub images: Vec<Image>,
}

/// Lightweight plugin descriptor resolved for a batch plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedPlugin {
    /// Plugin id.
    pub id: String,
    /// Plugin name.
    pub name: String,
    /// Outputs of other plugins this plugin reads.
    pub consumes: Vec<PluginArtifactConsumption>,
}

/// Single `(image, plugin)` execution step in a [`BatchPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct BatchWorkItem {
    /// Owning flight session id.
    pub session_id: Uuid,
    /// Session name.
    pub session_name: String,
    /// Id of the analysed image.
    pub image_id: Uuid,
    /// Path of the image.
    pub image_path: String,
    /// File name.
    pub file_name: String,
    /// MIME type of the file.
    pub mime_type: String,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Plugin name.
    pub plugin_name: String,
    /// Camera footprint of the photo, if it can be computed.
    pub photo_frame: Option<PhotoFrame>,
    /// Outputs of other plugins this run reads.
    pub consumes: Vec<PluginArtifactConsumption>,
}

/// Pure, fully expanded execution plan produced by [`plan_batch_work`].
#[derive(Debug, Clone, PartialEq)]
pub struct BatchPlan {
    /// Stable key of the scope, used to find an earlier batch.
    pub scope_key: String,
    /// Readable name of the scope.
    pub scope_label: String,
    /// Title shown for the batch.
    pub title: String,
    /// One work item per plugin and image.
    pub items: Vec<BatchWorkItem>,
    /// Number of DNG files left out because they have no JPEG sibling.
    pub skipped_dngs: usize,
    /// Number of images that can be analysed.
    pub analysable_image_count: usize,
    /// Number of plugins in the batch.
    pub plugin_count: usize,
    pub(crate) stored_artifacts: HashMap<(Uuid, String, String), VerifiedArtifactRef>,
}

/// Derives a turned [`PhotoFrame`] from a stored flight photo when it carries
/// GPS coordinates and a non-zero camera heading.
///
/// # Purity
/// Pure deterministic projection over `&Image`; zero I/O.
pub(crate) fn photo_frame_for_image(image: &Image) -> Option<PhotoFrame> {
    let frame = PhotoFrame {
        center_lon: image.location_lon?,
        center_lat: image.location_lat?,
        rotation_deg: image.heading_deg?,
    };
    frame.is_turned().then_some(frame)
}

// ---------------------------------------------------------------------------
// Pure Core: Classification, Selection, Planning & State Resolution
// ---------------------------------------------------------------------------

/// Returns `true` when `image` is a raw `.dng` row (by recorded format or file extension).
///
/// # Purity
/// Pure deterministic predicate over `&Image`; zero I/O.
pub(crate) fn is_dng_image(image: &Image) -> bool {
    match image.format.as_deref() {
        Some(fmt) => fmt.eq_ignore_ascii_case("dng"),
        None => Path::new(&image.file_path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dng")),
    }
}

/// Returns `true` when `image` is a standalone `.dng` with no paired JPEG sibling.
///
/// Paired DNGs (`raw_sibling_id.is_some()` and `analysis_ready != Some(false)`)
/// are represented by their JPEG sibling and are neither executed directly nor
/// reported as skipped.
///
/// # Purity
/// Pure deterministic predicate over `&Image`; zero I/O.
pub(crate) fn is_standalone_dng(image: &Image) -> bool {
    is_dng_image(image) && (image.raw_sibling_id.is_none() || image.analysis_ready == Some(false))
}

/// Returns `true` when `image` is an RGB frame that plugins can analyse directly.
///
/// Excludes all `.dng` rows (preventing double analysis on `JPG + DNG` pairs) and
/// any row explicitly marked `analysis_ready == Some(false)`.
///
/// # Purity
/// Pure deterministic predicate over `&Image`; zero I/O.
pub(crate) fn is_analysable_rgb_frame(image: &Image) -> bool {
    !is_dng_image(image) && image.analysis_ready != Some(false)
}

/// Infers the canonical MIME type for a stored image row.
///
/// # Purity
/// Pure deterministic projection over `&Image`; zero I/O.
pub(crate) fn mime_type_for_image(image: &Image) -> String {
    let format = image
        .format
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let ext = Path::new(&image.file_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if format == "png" || ext == "png" {
        "image/png".to_string()
    } else if format == "tiff" || format == "tif" || ext == "tiff" || ext == "tif" {
        "image/tiff".to_string()
    } else if format == "webp" || ext == "webp" {
        "image/webp".to_string()
    } else {
        "image/jpeg".to_string()
    }
}

/// Extracts a display file name from a stored path.
///
/// # Purity
/// Pure lexical path projection; zero filesystem I/O.
pub(crate) fn file_name_for_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// Formats the structured per-image spatial layer name for Map Explorer:
/// `"{Nama Plugin} · {Nama Sesi} · {Nama File}"`.
///
/// # Purity
/// Pure string formatting; zero side effects.
pub(crate) fn batch_layer_name(plugin_name: &str, session_name: &str, file_name: &str) -> String {
    format!("{plugin_name} · {session_name} · {file_name}")
}

/// Selects and validates plugins for a batch run from an immutable registry snapshot.
///
/// When `requested_ids` is `None` or empty, returns all currently enabled plugins
/// sorted deterministically by `(name_lowercase, id)`. When explicit IDs are given,
/// deduplicates preserving caller order and rejects any missing or disabled plugin.
///
/// # Purity
/// Pure deterministic selection over `&PluginRegistry`; zero I/O, zero mutation.
pub(crate) fn select_batch_plugins(
    registry: &PluginRegistry,
    requested_ids: Option<&[String]>,
) -> Result<Vec<PlannedPlugin>, CommandError> {
    let explicit: Vec<&str> = match requested_ids {
        Some(ids) if !ids.is_empty() => {
            let (deduped, _) = ids.iter().fold(
                (
                    Vec::with_capacity(ids.len()),
                    HashSet::with_capacity(ids.len()),
                ),
                |(mut acc, mut seen), id| {
                    if seen.insert(id.as_str()) {
                        acc.push(id.as_str());
                    }
                    (acc, seen)
                },
            );
            deduped
        }
        _ => Vec::new(),
    };

    if explicit.is_empty() {
        let enabled: Vec<PlannedPlugin> = registry
            .plugins
            .values()
            .filter(|bundle| bundle.enabled)
            .map(|bundle| PlannedPlugin {
                id: bundle.manifest.metadata.id.clone(),
                name: bundle.manifest.metadata.name.clone(),
                consumes: bundle.manifest.consumes.clone(),
            })
            .collect();
        if enabled.is_empty() {
            return Err(CommandError {
                code: "NO_ENABLED_PLUGINS".to_string(),
                message: "No enabled plugins are available to run.".to_string(),
            });
        }
        return Ok(sort_plugins_by_dependencies(&enabled));
    }

    explicit
        .into_iter()
        .map(|plugin_id| {
            let bundle = registry
                .plugins
                .get(plugin_id)
                .ok_or_else(|| PluginError::PluginUnavailable(plugin_id.to_string()))?;
            if !bundle.enabled {
                return Err(PluginError::PluginUnavailable(plugin_id.to_string()).into());
            }
            Ok(PlannedPlugin {
                id: bundle.manifest.metadata.id.clone(),
                name: bundle.manifest.metadata.name.clone(),
                consumes: bundle.manifest.consumes.clone(),
            })
        })
        .collect()
}

/// Builds a deterministic, flat sequential [`BatchPlan`] from sessions and plugins.
///
/// Rules enforced:
/// - Rejects empty `plugins` with `NO_ENABLED_PLUGINS`.
/// - Counts standalone `.dng` images into `skipped_dngs`.
/// - Includes every analysable RGB frame (`!is_dng && analysis_ready != Some(false)`)
///   exactly once per plugin in `session -> image -> plugin` order.
/// - Rejects scopes with zero analysable images with `NO_ANALYSABLE_IMAGES`.
///
/// # Purity
/// Pure deterministic planner over borrowed slices; zero I/O, zero mutation.
pub fn plan_batch_work(
    scope_key: String,
    scope_label: String,
    sessions: &[PlannedSessionImages],
    plugins: &[PlannedPlugin],
) -> Result<BatchPlan, CommandError> {
    if plugins.is_empty() {
        return Err(CommandError {
            code: "NO_ENABLED_PLUGINS".to_string(),
            message: "No enabled plugins are available to run.".to_string(),
        });
    }

    let skipped_dngs: usize = sessions
        .iter()
        .flat_map(|session| session.images.iter())
        .filter(|image| is_standalone_dng(image))
        .count();

    let analysable_pairs: Vec<(&PlannedSessionImages, &Image)> = sessions
        .iter()
        .flat_map(|session| {
            session
                .images
                .iter()
                .filter(|image| is_analysable_rgb_frame(image))
                .map(move |image| (session, image))
        })
        .collect();

    if analysable_pairs.is_empty() {
        let message = if skipped_dngs > 0 {
            format!(
                "No analysable RGB images found ({skipped_dngs} standalone DNG file(s) skipped)."
            )
        } else {
            "No analysable RGB images found in the selected target.".to_string()
        };
        return Err(CommandError {
            code: "NO_ANALYSABLE_IMAGES".to_string(),
            message,
        });
    }

    let items: Vec<BatchWorkItem> = analysable_pairs
        .iter()
        .flat_map(|(session, image)| {
            let file_name = file_name_for_path(&image.file_path);
            let mime_type = mime_type_for_image(image);
            let photo_frame = photo_frame_for_image(image);
            plugins.iter().map(move |plugin| BatchWorkItem {
                session_id: session.session_id,
                session_name: session.session_name.clone(),
                image_id: image.id,
                image_path: image.file_path.clone(),
                file_name: file_name.clone(),
                mime_type: mime_type.clone(),
                plugin_id: plugin.id.clone(),
                plugin_name: plugin.name.clone(),
                photo_frame,
                consumes: plugin.consumes.clone(),
            })
        })
        .collect();

    let title = if plugins.len() == 1 {
        format!("Analisis · {}", plugins[0].name)
    } else {
        format!("Analisis batch ({} plugin)", plugins.len())
    };

    Ok(BatchPlan {
        scope_key,
        scope_label,
        title,
        items,
        skipped_dngs,
        analysable_image_count: analysable_pairs.len(),
        plugin_count: plugins.len(),
        stored_artifacts: HashMap::new(),
    })
}

/// Immutable accumulator tracking batch execution progress.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BatchProgress {
    pub done: usize,
    pub failed_count: usize,
    pub last_error: Option<String>,
    pub cancelled: bool,
}

/// Outcome of executing and publishing a single `(image, plugin)` batch item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchItemOutcome {
    Succeeded,
    Failed(String),
    Cancelled,
}

/// Pure state transition advancing [`BatchProgress`] from one [`BatchItemOutcome`].
///
/// # Purity
/// Pure immutable reducer; zero I/O, zero in-place external mutation.
pub(crate) fn advance_batch_progress(
    progress: BatchProgress,
    outcome: BatchItemOutcome,
) -> BatchProgress {
    match outcome {
        BatchItemOutcome::Succeeded => BatchProgress {
            done: progress.done + 1,
            ..progress
        },
        BatchItemOutcome::Failed(message) => BatchProgress {
            done: progress.done + 1,
            failed_count: progress.failed_count + 1,
            last_error: Some(message),
            ..progress
        },
        BatchItemOutcome::Cancelled => BatchProgress {
            cancelled: true,
            ..progress
        },
    }
}

/// Computes the terminal `(TaskState, Option<String>)` for a completed batch run.
///
/// # Purity
/// Pure deterministic state classifier; zero side effects.
pub(crate) fn resolve_batch_final_state(
    cancelled: bool,
    total: usize,
    failed_count: usize,
    last_error: Option<String>,
) -> (TaskState, Option<String>) {
    if cancelled {
        (TaskState::Cancelled, last_error)
    } else if total > 0 && failed_count == total {
        (
            TaskState::Failed,
            Some(last_error.unwrap_or_else(|| "All batch analysis items failed".to_string())),
        )
    } else if failed_count > 0 {
        (TaskState::Warn, last_error)
    } else {
        (TaskState::Done, None)
    }
}

// ---------------------------------------------------------------------------
// Imperative Shell: SQLite Resolution & Async Sequential Runner
// ---------------------------------------------------------------------------

/// Runs blocking batch DB/publish work on Tokio's blocking pool and flattens
/// the join error into `STATE_ERROR`.
async fn run_blocking<T, F>(what: &'static str, work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| CommandError {
            code: "STATE_ERROR".to_string(),
            message: format!("{what} failed: {err}"),
        })?
}

/// Loads the sessions and stored images for `scope` via Module 1's Diesel [`SessionStore`].
///
/// For `BatchTargetScope::Image`, a paired DNG transparently resolves to its
/// linked JPEG sibling (consistent with Module 1's `analysis_input`), while a
/// standalone DNG stays as-is so [`plan_batch_work`] counts it as skipped and
/// reports `NO_ANALYSABLE_IMAGES`.
///
/// # Purity
/// Impure — reads project, session, and image rows from SQLite via [`SessionStore`].
fn load_scope_sessions(
    store: &SessionStore,
    scope: &BatchTargetScope,
) -> Result<(String, String, Vec<PlannedSessionImages>), CommandError> {
    match scope {
        BatchTargetScope::Project { project_id } => {
            let project = store.get_project(*project_id)?;
            let sessions = store.get_sessions_by_project(*project_id)?;
            let planned = sessions
                .into_iter()
                .map(|session| {
                    let images = store.get_images_by_session(session.id)?;
                    Ok(PlannedSessionImages {
                        session_id: session.id,
                        session_name: session.name,
                        images,
                    })
                })
                .collect::<Result<Vec<_>, crate::modules::module_01::error::SessionError>>()?;
            Ok((
                format!("project:{project_id}"),
                format!("Project: {}", project.name),
                planned,
            ))
        }
        BatchTargetScope::Session { session_id } => {
            let session = store.get_session(*session_id)?;
            let images = store.get_images_by_session(session.id)?;
            Ok((
                format!("session:{session_id}"),
                session.name.clone(),
                vec![PlannedSessionImages {
                    session_id: session.id,
                    session_name: session.name,
                    images,
                }],
            ))
        }
        BatchTargetScope::Image { image_id } => {
            let image = store.get_image(*image_id)?;
            let session = store.get_session(image.session_id)?;
            let resolved = if is_dng_image(&image) {
                match image.raw_sibling_id {
                    Some(sibling_id) => store.get_image(sibling_id).unwrap_or(image),
                    None => image,
                }
            } else {
                image
            };
            let label = format!(
                "{} · {}",
                session.name,
                file_name_for_path(&resolved.file_path)
            );
            Ok((
                format!("image:{}", resolved.id),
                label,
                vec![PlannedSessionImages {
                    session_id: session.id,
                    session_name: session.name,
                    images: vec![resolved],
                }],
            ))
        }
    }
}

/// Projects all installed plugins and enabled IDs from a registry snapshot for dependency checks.
fn registry_dependency_snapshot(
    registry: &PluginRegistry,
) -> (HashMap<String, PlannedPlugin>, HashSet<String>) {
    let mut installed = HashMap::with_capacity(registry.plugins.len());
    let mut enabled_ids = HashSet::new();
    for (id, bundle) in &registry.plugins {
        installed.insert(
            id.clone(),
            PlannedPlugin {
                id: bundle.manifest.metadata.id.clone(),
                name: bundle.manifest.metadata.name.clone(),
                consumes: bundle.manifest.consumes.clone(),
            },
        );
        if bundle.enabled {
            enabled_ids.insert(id.clone());
        }
    }
    (installed, enabled_ids)
}

/// Collects analysable RGB image IDs and standalone DNG skip counts across planned sessions. Pure.
fn analysable_image_ids_from_sessions(sessions: &[PlannedSessionImages]) -> (Vec<Uuid>, usize) {
    let mut image_ids = Vec::new();
    let mut skipped_dngs = 0usize;
    for session in sessions {
        for image in &session.images {
            if is_analysable_rgb_frame(image) {
                image_ids.push(image.id);
            } else if is_standalone_dng(image) {
                skipped_dngs += 1;
            }
        }
    }
    (image_ids, skipped_dngs)
}

/// Maps blocking preflight dependency issues to a deterministic [`CommandError`]. Pure.
fn dependency_preflight_error(report: &BatchPreflightReport) -> CommandError {
    let has_wrong_order = report
        .issues
        .iter()
        .any(|issue| issue.kind == BatchDependencyIssueKind::WrongOrder);
    let code = if has_wrong_order {
        "DEPENDENCY_ORDER_INVALID"
    } else {
        "MISSING_UPSTREAM_ARTIFACT"
    };
    let details: Vec<String> = report
        .issues
        .iter()
        .map(|issue| match issue.kind {
            BatchDependencyIssueKind::WrongOrder => format!(
                "'{}' must run after '{}' (produces '{}')",
                issue.consumer_name, issue.producer_name, issue.artifact
            ),
            BatchDependencyIssueKind::MissingUpstreamArtifact => format!(
                "'{}' requires '{}' from '{}' ({}/{} image(s) missing)",
                issue.consumer_name,
                issue.artifact,
                issue.producer_name,
                issue.missing_image_count,
                issue.total_image_count
            ),
            BatchDependencyIssueKind::ProducerUnavailable => format!(
                "'{}' requires '{}' from '{}', which is disabled or not installed",
                issue.consumer_name, issue.artifact, issue.producer_name
            ),
        })
        .collect();
    CommandError {
        code: code.to_string(),
        message: details.join("; "),
    }
}

/// Inspects dependency ordering and stored upstream artifact readiness without starting a job.
///
/// # Purity
/// Imperative shell: reads `state.plugins` lock, queries SQLite, and checks disk files.
pub(crate) async fn inspect_plugin_batch_preflight(
    state: &crate::AppState,
    result_store: &ResultStore,
    session_store: &SessionStore,
    request: &StartPluginBatchRequest,
) -> Result<BatchPreflightReport, CommandError> {
    let (plugins, installed, enabled_ids) = {
        let registry = state.plugins.read().await;
        let selected = select_batch_plugins(&registry, request.plugin_ids.as_deref())?;
        let (inst, en) = registry_dependency_snapshot(&registry);
        (selected, inst, en)
    };

    let results_db = result_store.clone();
    let sessions_db = session_store.clone();
    let scope = request.scope.clone();
    let plugins_for_db = plugins.clone();
    let (analysable_image_ids, skipped_dngs, verified_stored) =
        run_blocking("Batch inspection", move || {
            let (_, _, sessions) = load_scope_sessions(&sessions_db, &scope)?;
            let (image_ids, skipped) = analysable_image_ids_from_sessions(&sessions);
            let stored =
                load_verified_stored_artifacts(&results_db, &image_ids, &plugins_for_db, |p| {
                    p.is_file()
                })?;
            Ok((image_ids, skipped, stored))
        })
        .await?;

    Ok(evaluate_batch_dependencies(
        &plugins,
        &installed,
        &enabled_ids,
        &analysable_image_ids,
        &verified_stored,
        skipped_dngs,
    ))
}

/// Synchronously validates `request` against the plugin registry and Diesel ORM and
/// produces a [`BatchPlan`] ready for background execution.
///
/// # Purity
/// Imperative shell: reads `state.plugins` under a short async read lock and
/// queries Diesel [`SessionStore`] + [`ResultStore`] on `tokio::task::spawn_blocking`.
pub(crate) async fn prepare_plugin_batch(
    state: &crate::AppState,
    result_store: &ResultStore,
    session_store: &SessionStore,
    request: &StartPluginBatchRequest,
) -> Result<BatchPlan, CommandError> {
    let (plugins, installed, enabled_ids) = {
        let registry = state.plugins.read().await;
        let selected = select_batch_plugins(&registry, request.plugin_ids.as_deref())?;
        let (inst, en) = registry_dependency_snapshot(&registry);
        (selected, inst, en)
    };

    let results_db = result_store.clone();
    let sessions_db = session_store.clone();
    let scope = request.scope.clone();
    let plugins_for_db = plugins.clone();
    let (scope_key, scope_label, sessions, stored_artifacts) =
        run_blocking("Batch planning", move || {
            let (key, label, sessions) = load_scope_sessions(&sessions_db, &scope)?;
            let (image_ids, _) = analysable_image_ids_from_sessions(&sessions);
            let stored =
                load_verified_stored_artifacts(&results_db, &image_ids, &plugins_for_db, |p| {
                    p.is_file()
                })?;
            Ok((key, label, sessions, stored))
        })
        .await?;

    let mut plan = plan_batch_work(scope_key, scope_label, &sessions, &plugins)?;
    let (analysable_image_ids, _) = analysable_image_ids_from_sessions(&sessions);
    let report = evaluate_batch_dependencies(
        &plugins,
        &installed,
        &enabled_ids,
        &analysable_image_ids,
        &stored_artifacts,
        plan.skipped_dngs,
    );
    if !report.ready {
        return Err(dependency_preflight_error(&report));
    }
    plan.stored_artifacts = stored_artifacts;
    Ok(plan)
}

/// Executes a pre-registered [`BatchPlan`] sequentially, isolating failures per
/// item, chaining upstream artifacts into downstream plugin parameters, persisting
/// metrics to SQLite, publishing per-image spatial layers, and streaming progress
/// snapshots via `emit`.
///
/// # Purity
/// Imperative shell: spawns isolated plugin subprocesses, mutates
/// [`BackgroundTasks`], writes SQLite/map storage, and emits IPC events.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_planned_batch(
    app: Option<tauri::AppHandle>,
    state: &crate::AppState,
    result_store: &ResultStore,
    session_store: &SessionStore,
    tasks: &BackgroundTasks,
    map_target: MapPersistTarget,
    plan: BatchPlan,
    task_id: String,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(&TaskSnapshot) + Send + Sync,
) -> TaskSnapshot {
    let total = plan.items.len();
    let mut progress = BatchProgress::default();
    let planned_in_batch: HashSet<String> = plan
        .items
        .iter()
        .map(|item| item.plugin_id.clone())
        .collect();
    let mut verified_stored = plan.stored_artifacts;
    let mut in_batch_artifacts: HashMap<(Uuid, String, String), VerifiedArtifactRef> =
        HashMap::new();
    let mut in_batch_failed: HashSet<(Uuid, String)> = HashSet::new();

    for item in plan.items {
        if cancel.load(Ordering::Relaxed) {
            progress = advance_batch_progress(progress, BatchItemOutcome::Cancelled);
            break;
        }

        let current_label = format!("{} · {}", item.file_name, item.plugin_name);
        if let Some(snapshot) = tasks.update(&task_id, |task| {
            task.current = Some(current_label.clone());
        }) {
            emit(&snapshot);
        }

        // Drop any stored fallback path if deleted from disk after plan creation.
        for rule in &item.consumes {
            if !planned_in_batch.contains(&rule.from_plugin) {
                let key = (
                    item.image_id,
                    rule.from_plugin.clone(),
                    rule.artifact.clone(),
                );
                if let Some(art) = verified_stored.get(&key) {
                    if !tokio::fs::try_exists(&art.file_path).await.unwrap_or(false) {
                        verified_stored.remove(&key);
                    }
                }
            }
        }

        let outcome = match resolve_chained_parameters(
            item.image_id,
            &item.file_name,
            &item.consumes,
            &planned_in_batch,
            &in_batch_artifacts,
            &in_batch_failed,
            &verified_stored,
        ) {
            ChainResolution::Blocked(reason) => {
                in_batch_failed.insert((item.image_id, item.plugin_id.clone()));
                BatchItemOutcome::Failed(reason)
            }
            ChainResolution::Ready(chained_params) => {
                let item_ctx = BatchItemContext {
                    app: app.clone(),
                    state,
                    result_store,
                    session_store,
                    map_target: &map_target,
                };
                let (item_outcome, produced) =
                    execute_and_publish_item(&item_ctx, &item, &cancel, chained_params).await;

                match (&item_outcome, produced) {
                    (BatchItemOutcome::Succeeded, Some(artifacts)) => {
                        for (art_key, art) in artifacts {
                            in_batch_artifacts.insert(
                                (item.image_id, item.plugin_id.clone(), art_key),
                                VerifiedArtifactRef {
                                    file_path: art.file_path,
                                    format: art.format,
                                },
                            );
                        }
                    }
                    (BatchItemOutcome::Failed(_), _) => {
                        in_batch_failed.insert((item.image_id, item.plugin_id.clone()));
                    }
                    _ => {}
                }
                item_outcome
            }
        };

        let is_cancelled = matches!(outcome, BatchItemOutcome::Cancelled);
        progress = advance_batch_progress(progress, outcome);
        if is_cancelled {
            break;
        }

        if let Some(snapshot) = tasks.update(&task_id, |task| {
            task.done = progress.done;
            task.unscorable = progress.failed_count;
            task.current = Some(current_label.clone());
        }) {
            emit(&snapshot);
        }
    }

    let (final_state, final_error) = resolve_batch_final_state(
        progress.cancelled,
        total,
        progress.failed_count,
        progress.last_error,
    );

    let finished = tasks.finish(&task_id, final_state, final_error.clone());
    let final_snapshot = finished.unwrap_or_else(|| TaskSnapshot {
        id: task_id,
        kind: TaskKind::PluginBatch,
        title: plan.title,
        session_id: plan.scope_key,
        session_name: plan.scope_label,
        state: final_state,
        done: progress.done,
        total,
        unscorable: progress.failed_count,
        skipped: plan.skipped_dngs,
        current: None,
        error: final_error,
        started_at: chrono::Utc::now().to_rfc3339(),
        finished_at: Some(chrono::Utc::now().to_rfc3339()),
    });
    emit(&final_snapshot);
    final_snapshot
}

/// Shared runtime handles and persistence targets for running a single batch item.
struct BatchItemContext<'a> {
    app: Option<tauri::AppHandle>,
    state: &'a crate::AppState,
    result_store: &'a ResultStore,
    session_store: &'a SessionStore,
    map_target: &'a MapPersistTarget,
}

/// Executes one `(image, plugin)` item and publishes its outputs, mapping all
/// subprocess and publishing paths into a single [`BatchItemOutcome`] and returning
/// produced artifacts on success for downstream chaining.
async fn execute_and_publish_item(
    ctx: &BatchItemContext<'_>,
    item: &BatchWorkItem,
    cancel: &AtomicBool,
    parameters: HashMap<String, serde_json::Value>,
) -> (
    BatchItemOutcome,
    Option<HashMap<String, VerifiedArtifactDto>>,
) {
    let job_request = StartJobRequestDto {
        plugin_id: item.plugin_id.clone(),
        session_id: Some(item.session_id.to_string()),
        target_image_path: item.image_path.clone(),
        mime_type: item.mime_type.clone(),
        aoi: None,
        parameters,
        metadata: None,
    };

    match executor::run_job_and_wait(
        job_request,
        ctx.app.clone(),
        ctx.state,
        ctx.session_store,
        cancel,
    )
    .await
    {
        Err(err) if err.code == "CANCELLED" && cancel.load(Ordering::Relaxed) => {
            (BatchItemOutcome::Cancelled, None)
        }
        Err(err) => (
            BatchItemOutcome::Failed(format!(
                "{} ({}): {}",
                item.file_name, item.plugin_name, err.message
            )),
            None,
        ),
        Ok(job_result) if job_result.status == "failure" => {
            let msg = job_result
                .error
                .unwrap_or_else(|| "Plugin reported execution failure".to_string());
            (
                BatchItemOutcome::Failed(format!(
                    "{} ({}): {}",
                    item.file_name, item.plugin_name, msg
                )),
                None,
            )
        }
        Ok(job_result) => {
            let publish_outcome = publish_batch_item(
                ctx.app.clone(),
                ctx.result_store.clone(),
                ctx.map_target.clone(),
                item,
                &job_result,
            )
            .await;

            match publish_outcome {
                // Metrics are stored in `plugin_image_result`; `NO_MAP_OUTPUT` (e.g. non-geotagged
                // photo) is still a valid run whose artifacts can be consumed downstream.
                Ok(()) => (BatchItemOutcome::Succeeded, Some(job_result.artifacts)),
                Err(err) if err.code == "NO_MAP_OUTPUT" => {
                    (BatchItemOutcome::Succeeded, Some(job_result.artifacts))
                }
                Err(err) => (
                    BatchItemOutcome::Failed(format!(
                        "{} ({}): {}",
                        item.file_name, item.plugin_name, err.message
                    )),
                    None,
                ),
            }
        }
    }
}

/// Publishes one completed batch item's metrics & artifacts on Tokio's blocking pool.
async fn publish_batch_item(
    app: Option<tauri::AppHandle>,
    result_store: ResultStore,
    map_target: MapPersistTarget,
    item: &BatchWorkItem,
    job_result: &crate::plugin_manager::models::StandardJobResultDto,
) -> Result<(), CommandError> {
    let result_json = serde_json::to_value(job_result).map_err(|err| CommandError {
        code: "SERIALIZATION_ERROR".to_string(),
        message: format!("Failed to serialize plugin result: {err}"),
    })?;
    let layer_name = batch_layer_name(&item.plugin_name, &item.session_name, &item.file_name);
    let image_id = item.image_id.to_string();
    let session_id = item.session_id.to_string();
    let plugin_id = item.plugin_id.clone();
    let photo_frame = item.photo_frame;

    run_blocking("Publish", move || {
        publish_plugin_run_with_target(
            app.as_ref(),
            &result_store,
            &map_target,
            &result_json,
            Some(layer_name),
            Some(&image_id),
            None,
            Some(&session_id),
            Some(&plugin_id),
            None,
            None,
            photo_frame,
        )
        .map(|_| ())
    })
    .await
}

/// Validates, registers, and runs a complete plugin batch to completion.
///
/// Used directly by headless e2e tests (`commands/e2e_tests.rs`) without a Tauri
/// runtime, using an isolated `map_target`.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) async fn run_plugin_batch_impl(
    app: Option<tauri::AppHandle>,
    state: &crate::AppState,
    result_store: &ResultStore,
    session_store: &SessionStore,
    tasks: &BackgroundTasks,
    map_target: MapPersistTarget,
    request: StartPluginBatchRequest,
    emit: impl Fn(&TaskSnapshot) + Send + Sync,
) -> Result<TaskSnapshot, CommandError> {
    let plan = prepare_plugin_batch(state, result_store, session_store, &request).await?;
    let started = tasks
        .try_start(
            TaskKind::PluginBatch,
            &plan.title,
            &plan.scope_key,
            &plan.scope_label,
            plan.items.len(),
            plan.skipped_dngs,
        )
        .ok_or_else(|| CommandError {
            code: "BATCH_ALREADY_RUNNING".to_string(),
            message: "An analysis batch is already running for this target.".to_string(),
        })?;
    emit(&started.snapshot);

    Ok(run_planned_batch(
        app,
        state,
        result_store,
        session_store,
        tasks,
        map_target,
        plan,
        started.snapshot.id,
        started.cancel,
        emit,
    )
    .await)
}

// ---------------------------------------------------------------------------
// Pure Core Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_manager::models::{
        InputsSpec, PluginBundle, PluginManifest, PluginMetadata, PluginRuntime,
    };
    use std::path::PathBuf;

    fn sample_image(
        session_id: Uuid,
        name: &str,
        format: Option<&str>,
        raw_sibling_id: Option<Uuid>,
        analysis_ready: Option<bool>,
    ) -> Image {
        Image {
            id: Uuid::new_v4(),
            session_id,
            file_path: format!("/library/{name}"),
            location_lat: Some(-6.2),
            location_lon: Some(106.8),
            captured_at: None,
            gps_altitude_m: Some(50.0),
            heading_deg: None,
            width: Some(1000),
            height: Some(800),
            format: format.map(str::to_string),
            make: None,
            camera_model: None,
            source_path: None,
            content_hash: None,
            file_size: None,
            raw_sibling_id,
            analysis_ready,
            blur_score: None,
            is_blurry: None,
            exposure_status: None,
            focal_length_mm: None,
            focal_length_35mm: None,
            relative_altitude_m: None,
            gsd_m: None,
            gsd_source: None,
            footprint_bounds: None,
        }
    }

    fn sample_bundle(id: &str, name: &str, enabled: bool) -> PluginBundle {
        PluginBundle {
            install_path: PathBuf::from(format!("/plugins/{id}")),
            manifest: PluginManifest {
                schema: None,
                manifest_version: 1,
                metadata: PluginMetadata {
                    id: id.to_string(),
                    name: name.to_string(),
                    version: "1.0.0".to_string(),
                    author: None,
                    license: None,
                    description: "test".to_string(),
                    category: None,
                    tags: vec![],
                    min_core_version: None,
                },
                runtime: PluginRuntime {
                    runtime_type: "python".to_string(),
                    entrypoint: "main.py".to_string(),
                    min_python_version: None,
                    dependencies_file: None,
                    healthcheck_flag: Some("--healthcheck".to_string()),
                },
                execution: None,
                assets: vec![],
                consumes: vec![],
            },
            inputs_spec: InputsSpec {
                granularity: "single_image".to_string(),
                supported_mime_types: vec!["image/jpeg".to_string()],
                requires_metadata: vec![],
                optional_metadata: vec![],
                supports_aoi: false,
                aoi_format: None,
            },
            inputs_raw: serde_json::json!({}),
            parameters_raw: serde_json::json!([]),
            outputs_raw: serde_json::json!({}),
            enabled,
            health_status: "healthy".to_string(),
            custom_parameters: serde_json::json!({}),
        }
    }

    #[test]
    fn batch_request_serde_round_trip_matches_ipc_contract() {
        let project_id = Uuid::new_v4();
        let req = StartPluginBatchRequest {
            scope: BatchTargetScope::Project { project_id },
            plugin_ids: Some(vec!["p1".to_string()]),
        };
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["scope"]["kind"], "project");
        assert_eq!(json["scope"]["project_id"], project_id.to_string());
        assert_eq!(json["pluginIds"], serde_json::json!(["p1"]));
        let decoded: StartPluginBatchRequest = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, req);

        let session_id = Uuid::new_v4();
        let raw_session = serde_json::json!({
            "scope": { "kind": "session", "session_id": session_id.to_string() }
        });
        let decoded_session: StartPluginBatchRequest = serde_json::from_value(raw_session).unwrap();
        assert_eq!(
            decoded_session.scope,
            BatchTargetScope::Session { session_id }
        );
        assert!(decoded_session.plugin_ids.is_none());

        let image_id = Uuid::new_v4();
        let raw_image = serde_json::json!({
            "scope": { "kind": "image", "image_id": image_id.to_string() },
            "pluginIds": []
        });
        let decoded_image: StartPluginBatchRequest = serde_json::from_value(raw_image).unwrap();
        assert_eq!(decoded_image.scope, BatchTargetScope::Image { image_id });
        assert_eq!(decoded_image.plugin_ids, Some(vec![]));
    }

    #[test]
    fn plan_batch_work_skips_standalone_dngs_and_avoids_pair_duplication() {
        let s1 = Uuid::new_v4();
        let jpg_paired = sample_image(s1, "DJI_0001.JPG", Some("jpeg"), None, Some(true));
        let dng_paired = sample_image(
            s1,
            "DJI_0001.DNG",
            Some("dng"),
            Some(jpg_paired.id),
            Some(true),
        );
        let dng_standalone = sample_image(s1, "DJI_0002.DNG", Some("dng"), None, Some(false));
        let png_plain = sample_image(s1, "ORTHO_0003.PNG", Some("png"), None, Some(true));

        let sessions = vec![PlannedSessionImages {
            session_id: s1,
            session_name: "Sesi Pagi".to_string(),
            images: vec![
                jpg_paired.clone(),
                dng_paired,
                dng_standalone,
                png_plain.clone(),
            ],
        }];
        let plugins = vec![
            PlannedPlugin {
                id: "p-veg".to_string(),
                name: "Vegetation".to_string(),
                consumes: vec![],
            },
            PlannedPlugin {
                id: "p-tree".to_string(),
                name: "Tree Count".to_string(),
                consumes: vec![],
            },
        ];

        let plan = plan_batch_work(
            format!("session:{s1}"),
            "Sesi Pagi".to_string(),
            &sessions,
            &plugins,
        )
        .expect("valid plan");

        assert_eq!(plan.analysable_image_count, 2);
        assert_eq!(plan.skipped_dngs, 1);
        assert_eq!(plan.items.len(), 4);
        assert_eq!(plan.items[0].image_id, jpg_paired.id);
        assert_eq!(plan.items[0].plugin_id, "p-veg");
        assert_eq!(plan.items[0].mime_type, "image/jpeg");
        assert_eq!(plan.items[1].image_id, jpg_paired.id);
        assert_eq!(plan.items[1].plugin_id, "p-tree");
        assert_eq!(plan.items[2].image_id, png_plain.id);
        assert_eq!(plan.items[2].mime_type, "image/png");
        assert_eq!(plan.items[3].plugin_id, "p-tree");
    }

    #[test]
    fn plan_batch_work_rejects_empty_plugins_and_dng_only_sessions() {
        let s1 = Uuid::new_v4();
        let jpg = sample_image(s1, "a.jpg", Some("jpeg"), None, Some(true));
        let err_no_plugins = plan_batch_work(
            "k".to_string(),
            "l".to_string(),
            &[PlannedSessionImages {
                session_id: s1,
                session_name: "S1".to_string(),
                images: vec![jpg],
            }],
            &[],
        )
        .unwrap_err();
        assert_eq!(err_no_plugins.code, "NO_ENABLED_PLUGINS");

        let dng_only = sample_image(s1, "raw.dng", Some("dng"), None, Some(false));
        let err_no_images = plan_batch_work(
            "k".to_string(),
            "l".to_string(),
            &[PlannedSessionImages {
                session_id: s1,
                session_name: "S1".to_string(),
                images: vec![dng_only],
            }],
            &[PlannedPlugin {
                id: "p1".to_string(),
                name: "P1".to_string(),
                consumes: vec![],
            }],
        )
        .unwrap_err();
        assert_eq!(err_no_images.code, "NO_ANALYSABLE_IMAGES");
        assert!(err_no_images.message.contains("1 standalone DNG"));
    }

    #[test]
    fn select_batch_plugins_orders_deterministically_and_validates_explicit_ids() {
        let mut registry = PluginRegistry::new();
        registry.register(sample_bundle("z-plug", "Zeta", true));
        registry.register(sample_bundle("a-plug", "Alpha", true));
        registry.register(sample_bundle("off-plug", "Disabled", false));

        let all = select_batch_plugins(&registry, None).unwrap();
        let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["a-plug", "z-plug"]);

        let subset = select_batch_plugins(
            &registry,
            Some(&["z-plug".to_string(), "z-plug".to_string()]),
        )
        .unwrap();
        assert_eq!(subset.len(), 1);
        assert_eq!(subset[0].id, "z-plug");

        let disabled_err =
            select_batch_plugins(&registry, Some(&["off-plug".to_string()])).unwrap_err();
        assert_eq!(disabled_err.code, "PLUGIN_UNAVAILABLE");

        let missing_err = select_batch_plugins(&registry, Some(&["nope".to_string()])).unwrap_err();
        assert_eq!(missing_err.code, "PLUGIN_UNAVAILABLE");
    }

    #[test]
    fn resolve_batch_final_state_covers_all_terminal_outcomes() {
        assert_eq!(
            resolve_batch_final_state(false, 4, 0, None),
            (TaskState::Done, None)
        );
        assert_eq!(
            resolve_batch_final_state(false, 4, 1, Some("timeout".to_string())),
            (TaskState::Warn, Some("timeout".to_string()))
        );
        assert_eq!(
            resolve_batch_final_state(false, 2, 2, Some("crash".to_string())),
            (TaskState::Failed, Some("crash".to_string()))
        );
        assert_eq!(
            resolve_batch_final_state(true, 4, 1, Some("err".to_string())),
            (TaskState::Cancelled, Some("err".to_string()))
        );
    }

    #[test]
    fn batch_layer_name_follows_structured_format() {
        assert_eq!(
            batch_layer_name("Vegetation Coverage", "Sesi Pagi", "DJI_0042.JPG"),
            "Vegetation Coverage · Sesi Pagi · DJI_0042.JPG"
        );
    }

    #[test]
    fn advance_batch_progress_reduces_outcomes_immutably() {
        let p0 = BatchProgress::default();
        let p1 = advance_batch_progress(p0.clone(), BatchItemOutcome::Succeeded);
        let p2 = advance_batch_progress(p1.clone(), BatchItemOutcome::Failed("boom".to_string()));
        let p3 = advance_batch_progress(p2.clone(), BatchItemOutcome::Cancelled);

        assert_eq!(p0.done, 0);
        assert_eq!(p1.done, 1);
        assert_eq!(p1.failed_count, 0);
        assert_eq!(p2.done, 2);
        assert_eq!(p2.failed_count, 1);
        assert_eq!(p2.last_error.as_deref(), Some("boom"));
        assert!(!p2.cancelled);
        assert_eq!(p3.done, 2);
        assert!(p3.cancelled);
        assert_eq!(p3.last_error.as_deref(), Some("boom"));
    }

    #[test]
    fn select_batch_plugins_preserves_explicit_order_and_topologically_sorts_default() {
        use std::collections::BTreeMap;

        let mut registry = PluginRegistry::new();
        let mut set_params = BTreeMap::new();
        set_params.insert("mask_source".to_string(), serde_json::json!("file"));
        let consume_m4 = PluginArtifactConsumption {
            from_plugin: "z-producer".to_string(),
            artifact: "vegetation_mask".to_string(),
            path_param: "mask_path".to_string(),
            set_params,
            format_prefix: Some("image/".to_string()),
        };

        let mut consumer = sample_bundle("a-consumer", "Alpha Consumer", true);
        consumer.manifest.consumes = vec![consume_m4];
        let producer = sample_bundle("z-producer", "Zeta Producer", true);

        registry.register(consumer);
        registry.register(producer);

        let explicit = select_batch_plugins(
            &registry,
            Some(&["z-producer".to_string(), "a-consumer".to_string()]),
        )
        .unwrap();
        let explicit_ids: Vec<&str> = explicit.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(explicit_ids, vec!["z-producer", "a-consumer"]);

        // Default selection (None) must place producer ahead of consumer even when
        // the consumer sorts alphabetically first.
        let default_order = select_batch_plugins(&registry, None).unwrap();
        let default_ids: Vec<&str> = default_order.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(default_ids, vec!["z-producer", "a-consumer"]);
    }

    #[test]
    fn load_scope_sessions_orders_project_sessions_and_maps_missing_scopes() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("batch_scope.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        crate::modules::module_01::flight_session::init_schema(&conn).unwrap();

        let project_id = Uuid::new_v4();
        let undated_s = Uuid::new_v4();
        let late_s = Uuid::new_v4();
        let early_s = Uuid::new_v4();
        let img_b = Uuid::new_v4();
        let img_a = Uuid::new_v4();
        let paired_jpg = Uuid::new_v4();
        let paired_dng = Uuid::new_v4();

        conn.execute_batch(&format!(
            "INSERT INTO project (id, name, created_at, updated_at)
             VALUES ('{project_id}', 'North', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO session (id, project_id, name, date_start, status, created_at, updated_at)
             VALUES ('{undated_s}', '{project_id}', 'Undated', NULL, 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO session (id, project_id, name, date_start, status, created_at, updated_at)
             VALUES ('{late_s}', '{project_id}', 'Late', '2026-05-02T08:00:00', 'active', '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z');
             INSERT INTO session (id, project_id, name, date_start, status, created_at, updated_at)
             VALUES ('{early_s}', '{project_id}', 'Early', '2026-05-01T08:00:00', 'active', '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z');
             INSERT INTO image (id, session_id, file_path, location_lat, location_lon, width, height, gsd_m)
             VALUES ('{img_b}', '{late_s}', '/lib/b.jpg', -1.25, 116.85, 4000, 3000, 0.03);
             INSERT INTO image (id, session_id, file_path)
             VALUES ('{img_a}', '{late_s}', '/lib/a.jpg');
             INSERT INTO image (id, session_id, file_path)
             VALUES ('{paired_jpg}', '{early_s}', '/lib/DJI_01.JPG');
             INSERT INTO image (id, session_id, file_path, raw_sibling_id)
             VALUES ('{paired_dng}', '{early_s}', '/lib/DJI_01.DNG', '{paired_jpg}');"
        ))
        .unwrap();

        let store = SessionStore::new(db_path);

        let (proj_key, proj_label, proj_sessions) =
            load_scope_sessions(&store, &BatchTargetScope::Project { project_id }).unwrap();
        assert_eq!(proj_key, format!("project:{project_id}"));
        assert_eq!(proj_label, "Project: North");
        let names: Vec<&str> = proj_sessions
            .iter()
            .map(|s| s.session_name.as_str())
            .collect();
        assert_eq!(names, vec!["Early", "Late", "Undated"]);

        // `Session` scope preserves file_path order and computes Module 1 footprint_bounds.
        let (sess_key, sess_label, sess_rows) =
            load_scope_sessions(&store, &BatchTargetScope::Session { session_id: late_s }).unwrap();
        assert_eq!(sess_key, format!("session:{late_s}"));
        assert_eq!(sess_label, "Late");
        assert_eq!(sess_rows.len(), 1);
        assert_eq!(sess_rows[0].images[0].file_path, "/lib/a.jpg");
        assert_eq!(sess_rows[0].images[1].file_path, "/lib/b.jpg");
        assert!(sess_rows[0].images[1].footprint_bounds.is_some());

        // `Image` scope resolves paired DNG to its linked JPEG sibling.
        let (img_key, img_label, img_rows) = load_scope_sessions(
            &store,
            &BatchTargetScope::Image {
                image_id: paired_dng,
            },
        )
        .unwrap();
        assert_eq!(img_key, format!("image:{paired_jpg}"));
        assert_eq!(img_label, "Early · DJI_01.JPG");
        assert_eq!(img_rows[0].images[0].id, paired_jpg);

        // Missing IDs map to stable SessionError CommandError codes.
        let missing_proj = load_scope_sessions(
            &store,
            &BatchTargetScope::Project {
                project_id: Uuid::new_v4(),
            },
        )
        .unwrap_err();
        assert_eq!(missing_proj.code, "PROJECT_NOT_FOUND");

        let missing_sess = load_scope_sessions(
            &store,
            &BatchTargetScope::Session {
                session_id: Uuid::new_v4(),
            },
        )
        .unwrap_err();
        assert_eq!(missing_sess.code, "SESSION_NOT_FOUND");

        let missing_img = load_scope_sessions(
            &store,
            &BatchTargetScope::Image {
                image_id: Uuid::new_v4(),
            },
        )
        .unwrap_err();
        assert_eq!(missing_img.code, "IMAGE_NOT_FOUND");
    }
}
