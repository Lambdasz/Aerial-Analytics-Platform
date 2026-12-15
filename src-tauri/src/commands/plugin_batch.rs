//! Thin Tauri IPC command wrappers for bulk plugin status updates and batch
//! plugin execution across projects, flight sessions, or individual images.
//!
//! Business logic lives in [`crate::plugin_manager::lifecycle`] and
//! [`crate::plugin_manager::batch`].

use tauri::{AppHandle, Emitter, State};

use crate::commands::publish::MapPersistTarget;
use crate::models::background_task::{TaskKind, TaskSnapshot, BACKGROUND_TASK_EVENT};
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::batch::{
    inspect_plugin_batch_preflight, prepare_plugin_batch, run_planned_batch,
    StartPluginBatchRequest,
};
use crate::plugin_manager::batch_dependencies::BatchPreflightReport;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::lifecycle;
use crate::plugin_manager::models::PluginSummaryDto;
use crate::plugin_manager::result_store::ResultStore;
use crate::services::background_tasks::BackgroundTasks;
use crate::AppState;

/// Testable core behind [`set_plugins_status`].
pub(crate) async fn set_plugins_status_impl(
    state: &AppState,
    plugin_ids: &[String],
    enabled: bool,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    lifecycle::set_plugins_status_internal(plugin_ids, enabled, state)
        .await
        .map_err(Into::into)
}

/// Atomically enables or disables multiple plugins in one `plugin_state.yaml`
/// write and one registry write lock, returning the updated plugin summaries.
#[tauri::command]
pub async fn set_plugins_status(
    state: State<'_, AppState>,
    plugin_ids: Vec<String>,
    enabled: bool,
) -> Result<Vec<PluginSummaryDto>, CommandError> {
    set_plugins_status_impl(&state, &plugin_ids, enabled).await
}

/// Testable core behind [`inspect_plugin_batch`].
pub(crate) async fn inspect_plugin_batch_impl(
    state: &AppState,
    result_store: &ResultStore,
    session_store: &SessionStore,
    request: StartPluginBatchRequest,
) -> Result<BatchPreflightReport, CommandError> {
    inspect_plugin_batch_preflight(state, result_store, session_store, &request).await
}

/// Inspects dependency order and stored upstream artifact readiness for a batch run.
#[tauri::command]
pub async fn inspect_plugin_batch(
    state: State<'_, AppState>,
    result_store: State<'_, ResultStore>,
    session_store: State<'_, SessionStore>,
    request: StartPluginBatchRequest,
) -> Result<BatchPreflightReport, CommandError> {
    inspect_plugin_batch_impl(&state, &result_store, &session_store, request).await
}

/// Validates a batch execution request synchronously, registers a watchable
/// `TaskKind::PluginBatch` in [`BackgroundTasks`], spawns the sequential async
/// runner, and immediately returns the initial [`TaskSnapshot`].
#[tauri::command]
pub async fn start_plugin_batch(
    app: AppHandle,
    state: State<'_, AppState>,
    result_store: State<'_, ResultStore>,
    session_store: State<'_, SessionStore>,
    map_store: State<'_, crate::modules::module_03::MapStore>,
    tasks: State<'_, BackgroundTasks>,
    request: StartPluginBatchRequest,
) -> Result<TaskSnapshot, CommandError> {
    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;

    let plan = prepare_plugin_batch(&state, &result_store, &session_store, &request).await?;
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

    let initial_snapshot = started.snapshot.clone();
    let _ = app.emit(BACKGROUND_TASK_EVENT, &initial_snapshot);

    let state_cloned = state.inner().clone();
    let result_store_cloned = result_store.inner().clone();
    let session_store_cloned = session_store.inner().clone();
    let map_store_cloned = map_store.inner().clone();
    let tasks_cloned = tasks.inner().clone();
    let app_cloned = app.clone();
    let task_id = started.snapshot.id;
    let cancel = started.cancel;

    tauri::async_runtime::spawn(async move {
        let emit_app = app_cloned.clone();
        let _ = run_planned_batch(
            Some(app_cloned),
            &state_cloned,
            &result_store_cloned,
            &session_store_cloned,
            &tasks_cloned,
            MapPersistTarget::Store(map_store_cloned),
            plan,
            task_id,
            cancel,
            move |snapshot| {
                let _ = emit_app.emit(BACKGROUND_TASK_EVENT, snapshot);
            },
        )
        .await;
    });

    Ok(initial_snapshot)
}
