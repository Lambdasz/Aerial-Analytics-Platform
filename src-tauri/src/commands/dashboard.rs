//! Tauri commands for the Module 11 dashboard and exports.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::models::background_task::{TaskKind, TaskSnapshot, TaskState, BACKGROUND_TASK_EVENT};
use crate::modules::module_03::state::get_global_state;
use crate::modules::module_11::dashboard::{
    build_project_dashboard, list_plugin_results, read_plugin_output_document, PluginResultRow,
    ProjectDashboard,
};
use crate::modules::module_11::exports::{
    render_dashboard_json, render_plot_indicators_csv, render_plots_geojson,
    write_dashboard_json_to, write_plot_indicators_csv_to, write_plots_geojson_to,
};
use crate::modules::module_11::report::{render_report_string, write_report_to};
use crate::modules::module_11::repository::DashboardRepository;
use crate::plugin_manager::error::CommandError;
use crate::services::background_tasks::BackgroundTasks;

fn lock_error() -> CommandError {
    CommandError {
        code: "STATE_ERROR".to_string(),
        message: "Database lock poisoned while reading dashboard data".to_string(),
    }
}

fn storage_error(error: String) -> CommandError {
    CommandError {
        code: "EXPORT_ERROR".to_string(),
        message: error,
    }
}

/// Project-level summary of stored sessions, images, plots, plugin results and
/// the latest temporal comparison.
#[tauri::command]
pub fn get_project_dashboard(
    state: State<'_, crate::AppState>,
    project_id: String,
) -> Result<ProjectDashboard, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    build_project_dashboard(&conn, &project_id).map_err(|error| CommandError {
        code: "DASHBOARD_ERROR".to_string(),
        message: error.to_string(),
    })
}

/// Flattened plugin metric rows for the interactive result explorer.
#[tauri::command]
pub fn list_dashboard_plugin_results(
    state: State<'_, crate::AppState>,
    project_id: String,
    limit: Option<usize>,
) -> Result<Vec<PluginResultRow>, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    list_plugin_results(&conn, &project_id, limit.unwrap_or(200)).map_err(|error| CommandError {
        code: "DASHBOARD_ERROR".to_string(),
        message: error.to_string(),
    })
}

/// Reads the `plugin_output.json` artifact for a single stored image plugin run.
#[tauri::command]
pub fn get_dashboard_plugin_output(
    state: State<'_, crate::AppState>,
    project_id: String,
    image_id: String,
    plugin_id: String,
) -> Result<Option<serde_json::Value>, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    read_plugin_output_document(&conn, &project_id, &image_id, &plugin_id).map_err(|error| {
        CommandError {
            code: "DASHBOARD_ERROR".to_string(),
            message: error.to_string(),
        }
    })
}

fn default_download_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .download_dir()
        .unwrap_or_else(|_| get_global_state().storage_dir.join("exports"))
}

fn emit_snapshot(app: &AppHandle, snapshot: &TaskSnapshot) {
    let _ = app.emit(BACKGROUND_TASK_EVENT, snapshot);
}

/// Runs a dashboard export while reporting live status (Running -> Done/Failed)
/// into the shared sidebar `BackgroundTasks` panel.
fn run_tracked_export(
    app: &AppHandle,
    tasks: &BackgroundTasks,
    title: &str,
    scope_name: &str,
    write_fn: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<String, CommandError> {
    let scope_id = format!("export-{}", Uuid::new_v4());
    let started = tasks.try_start(
        TaskKind::DashboardExport,
        title,
        &scope_id,
        scope_name,
        1,
        0,
    );
    if let Some(ref task) = started {
        emit_snapshot(app, &task.snapshot);
    }

    match write_fn() {
        Ok(path) => {
            let saved = path.to_string_lossy().into_owned();
            if let Some(ref task) = started {
                let task_id = &task.snapshot.id;
                let _ = tasks.update(task_id, |snapshot| {
                    snapshot.done = 1;
                    snapshot.current = Some(saved.clone());
                });
                if let Some(finished) = tasks.finish(task_id, TaskState::Done, None) {
                    emit_snapshot(app, &finished);
                }
            }
            Ok(saved)
        }
        Err(error) => {
            if let Some(ref task) = started {
                if let Some(finished) =
                    tasks.finish(&task.snapshot.id, TaskState::Failed, Some(error.clone()))
                {
                    emit_snapshot(app, &finished);
                }
            }
            Err(storage_error(error))
        }
    }
}

/// Exports all plugin outputs as CSV (or returns the CSV text when `preview_only` is true).
#[tauri::command]
pub fn export_dashboard_plot_csv(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    tasks: State<'_, BackgroundTasks>,
    project_id: String,
    output_path: Option<String>,
    preview_only: Option<bool>,
) -> Result<String, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    if preview_only.unwrap_or(false) {
        return render_plot_indicators_csv(&conn, &project_id).map_err(storage_error);
    }
    let project_name = DashboardRepository::new(&conn).project_name(&project_id);
    let target_dir = default_download_dir(&app);
    run_tracked_export(
        &app,
        &tasks,
        "Ekspor CSV (Hasil plugin)",
        &project_name,
        || {
            write_plot_indicators_csv_to(
                &conn,
                &project_id,
                &target_dir,
                output_path.as_deref().map(Path::new),
            )
        },
    )
}

/// Exports plots as GeoJSON (or returns the GeoJSON text when `preview_only` is true).
#[tauri::command]
pub fn export_dashboard_plots_geojson(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    tasks: State<'_, BackgroundTasks>,
    project_id: String,
    output_path: Option<String>,
    preview_only: Option<bool>,
) -> Result<String, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    if preview_only.unwrap_or(false) {
        return render_plots_geojson(&conn, &project_id).map_err(storage_error);
    }
    let project_name = DashboardRepository::new(&conn).project_name(&project_id);
    let target_dir = default_download_dir(&app);
    run_tracked_export(&app, &tasks, "Ekspor GeoJSON (Plot)", &project_name, || {
        write_plots_geojson_to(
            &conn,
            &project_id,
            &target_dir,
            output_path.as_deref().map(Path::new),
        )
    })
}

/// Exports the dashboard snapshot as JSON (or returns the JSON text when `preview_only` is true).
#[tauri::command]
pub fn export_dashboard_json(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    tasks: State<'_, BackgroundTasks>,
    project_id: String,
    output_path: Option<String>,
    preview_only: Option<bool>,
) -> Result<String, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    if preview_only.unwrap_or(false) {
        return render_dashboard_json(&conn, &project_id).map_err(storage_error);
    }
    let project_name = DashboardRepository::new(&conn).project_name(&project_id);
    let target_dir = default_download_dir(&app);
    run_tracked_export(
        &app,
        &tasks,
        "Ekspor JSON (Ringkasan dasbor)",
        &project_name,
        || {
            write_dashboard_json_to(
                &conn,
                &project_id,
                &target_dir,
                output_path.as_deref().map(Path::new),
            )
        },
    )
}

/// Generates the printable HTML report (or returns the HTML text when `preview_only` is true).
#[tauri::command]
pub fn generate_dashboard_report(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    tasks: State<'_, BackgroundTasks>,
    project_id: String,
    output_path: Option<String>,
    preview_only: Option<bool>,
) -> Result<String, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    if preview_only.unwrap_or(false) {
        return render_report_string(&conn, &project_id).map_err(storage_error);
    }
    let project_name = DashboardRepository::new(&conn).project_name(&project_id);
    let target_dir = default_download_dir(&app);
    run_tracked_export(&app, &tasks, "Ekspor HTML (Laporan)", &project_name, || {
        write_report_to(
            &conn,
            &project_id,
            &target_dir,
            output_path.as_deref().map(Path::new),
        )
    })
}
