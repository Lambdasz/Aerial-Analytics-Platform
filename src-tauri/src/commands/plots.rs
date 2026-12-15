//! Tauri commands for Module 9 plot definition and listing.
//!
//! Thin wrappers: they take `AppState`'s database connection (and, for stored
//! plugin runs on flight photos, Module 1's `SessionStore`), delegate to
//! `modules::module_09`, and map errors to `CommandError`. Follows the
//! functional style rules NFR-9.1.6–9.1.7 (`src/modules/module-09/REQUIREMENTS.md`).

use crate::modules::module_01::orm::SessionStore;
use crate::modules::module_03::sp_result::types::LayerPayload;
use crate::modules::module_09::existing_results::{
    analyse_plots_from_existing_result_impl, list_matching_results, MatchingPluginResult,
};
use crate::modules::module_09::indicators::{
    list_indicators, normalise_indicators, save_indicators, IndicatorRecord,
};
pub use crate::modules::module_09::layer::PlotImportOutcome;
use crate::modules::module_09::layer::{
    import_candidates, import_outcome, plot_layer_id, plot_layer_name, plot_layer_payload,
    plot_layer_sync, LayerSync,
};
use crate::modules::module_09::mask_chain::{
    resolve_plot_mask_chain as resolve_mask_chain_impl, MaskChainStep, ProducedRun,
};
use crate::modules::module_09::photo_matching::{
    match_plot_photos as match_plot_photos_impl, PlotPhotoMatch,
};
use crate::modules::module_09::plots::{
    delete_plot as delete_plot_row, get_plot, insert_plot, list_plots as list_plot_rows,
    polygon_from_geometry, project_name, rename_plot as rename_plot_row, PlotError, PlotRecord,
};
use crate::plugin_manager::error::CommandError;
use serde_json::Value;
use std::collections::HashSet;
use tauri::{Manager, State};

fn lock_error() -> CommandError {
    CommandError {
        code: "STATE_ERROR".to_string(),
        message: "Database lock poisoned while accessing plots".to_string(),
    }
}

impl From<PlotError> for CommandError {
    fn from(error: PlotError) -> Self {
        CommandError {
            code: "PLOT_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}

/// Creates a plot from a GeoJSON polygon.
#[tauri::command]
pub fn create_plot(
    state: State<'_, crate::AppState>,
    project_id: Option<String>,
    session_id: Option<String>,
    name: String,
    geometry: Value,
    source_aoi_id: Option<String>,
) -> Result<PlotRecord, CommandError> {
    let polygon = polygon_from_geometry(&geometry)?;
    let conn = state.db.lock().map_err(|_| lock_error())?;
    Ok(insert_plot(
        &conn,
        project_id,
        session_id,
        &name,
        &polygon,
        source_aoi_id,
    )?)
}

/// Lists plots, optionally limited to one project.
#[tauri::command]
pub fn list_plots(
    state: State<'_, crate::AppState>,
    project_id: Option<String>,
) -> Result<Vec<PlotRecord>, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    Ok(list_plot_rows(&conn, project_id.as_deref())?)
}

/// Fetches a single plot.
#[tauri::command]
pub fn get_plot_by_id(
    state: State<'_, crate::AppState>,
    plot_id: String,
) -> Result<PlotRecord, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    get_plot(&conn, &plot_id)?.ok_or_else(|| CommandError {
        code: "PLOT_NOT_FOUND".to_string(),
        message: format!("plot '{plot_id}' not found"),
    })
}

/// Renames a plot.
#[tauri::command]
pub fn rename_plot(
    state: State<'_, crate::AppState>,
    plot_id: String,
    name: String,
) -> Result<PlotRecord, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    Ok(rename_plot_row(&conn, &plot_id, &name)?)
}

/// Deletes a plot.
#[tauri::command]
pub fn delete_plot(state: State<'_, crate::AppState>, plot_id: String) -> Result<(), CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    delete_plot_indicators_for(&conn, &plot_id)?;
    Ok(delete_plot_row(&conn, &plot_id)?)
}

/// Imports every polygon in a GeoJSON file as a plot.
#[tauri::command]
pub fn import_plots_into_project(
    state: State<'_, crate::AppState>,
    path: String,
    project_id: Option<String>,
) -> Result<PlotImportOutcome, CommandError> {
    let text = std::fs::read_to_string(&path).map_err(|error| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("cannot read '{path}': {error}"),
    })?;
    let parsed = crate::plot::parse_plots(&text).map_err(|error| CommandError {
        code: "INVALID_GEOJSON".to_string(),
        message: error,
    })?;

    let conn = state.db.lock().map_err(|_| lock_error())?;
    let (stored, skipped) = import_candidates(&conn, project_id, parsed);
    import_outcome(stored, skipped).map_err(|message| CommandError {
        code: "NO_PLOTS".to_string(),
        message,
    })
}

/// Stores the indicator values of one plugin run for one plot.
#[tauri::command]
pub fn save_plot_indicators(
    state: State<'_, crate::AppState>,
    plot_id: String,
    plugin_id: String,
    execution_id: Option<String>,
    metrics: Value,
) -> Result<usize, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    // The plot must exist, otherwise indicators would be orphaned.
    get_plot(&conn, &plot_id)?.ok_or_else(|| CommandError {
        code: "PLOT_NOT_FOUND".to_string(),
        message: format!("plot '{plot_id}' not found"),
    })?;
    let indicators = normalise_indicators(&metrics);
    Ok(save_indicators(
        &conn,
        &plot_id,
        &plugin_id,
        execution_id.as_deref(),
        &indicators,
    )?)
}

/// Lists stored indicators, optionally for one plot or one project.
#[tauri::command]
pub fn list_plot_indicators(
    state: State<'_, crate::AppState>,
    plot_id: Option<String>,
    project_id: Option<String>,
) -> Result<Vec<IndicatorRecord>, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    Ok(list_indicators(
        &conn,
        plot_id.as_deref(),
        project_id.as_deref(),
    )?)
}

/// Removes indicator rows when a plot is deleted (best effort inside delete).
fn delete_plot_indicators_for(
    conn: &rusqlite::Connection,
    plot_id: &str,
) -> Result<(), CommandError> {
    crate::modules::module_09::indicators::delete_plot_indicators(conn, plot_id)
        .map(|_| ())
        .map_err(Into::into)
}

/// Plots, indicators and project name needed to build a project's plot layer.
struct PlotLayerInputs {
    rows: Vec<PlotRecord>,
    indicators: Vec<IndicatorRecord>,
    project: Option<String>,
}

/// Reads [`PlotLayerInputs`]. The database lock is released before any Map
/// Explorer storage call.
fn plot_layer_inputs(
    state: &crate::AppState,
    project_id: Option<&str>,
) -> Result<PlotLayerInputs, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_error())?;
    Ok(PlotLayerInputs {
        rows: list_plot_rows(&conn, project_id)?,
        // All rows: plots without a project are listed too, so filter by plot id later.
        indicators: list_indicators(&conn, None, None)?,
        // The name only labels the layer; a missing project table never blocks it.
        project: project_name(&conn, project_id).ok().flatten(),
    })
}

/// Publishes every plot of a project as one map layer.
///
/// Plot boundaries become a vector layer (`display_preference: polygon`) so
/// Map Explorer can show, toggle and popup them without extra plumbing. The
/// popup lists name, area, perimeter and the latest indicator of every plugin
/// run on the plot (see `modules::module_09::layer`). Without `layer_name` the
/// layer is called `Plots — <project>`.
#[tauri::command]
pub fn publish_plots_layer(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
    map_store: State<'_, crate::modules::module_03::MapStore>,
    project_id: Option<String>,
    layer_name: Option<String>,
) -> Result<LayerPayload, CommandError> {
    use tauri::Emitter;

    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;
    let PlotLayerInputs {
        rows,
        indicators,
        project,
    } = plot_layer_inputs(&state, project_id.as_deref())?;
    let rows = Some(rows)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| CommandError {
            code: "NO_PLOTS".to_string(),
            message: "No plots to show on the map".to_string(),
        })?;

    let payload = plot_layer_payload(
        project_id.as_deref(),
        layer_name.or_else(|| Some(plot_layer_name(project.as_deref()))),
        &rows,
        &indicators,
        chrono::Utc::now().to_rfc3339(),
    );
    let saved = map_store.with_db(|conn| {
        crate::modules::module_03::sp_result::sqlite_store::save_spatial_result(conn, &payload)
            .map(|()| payload)
    })?;
    let _ = app.emit("spatial_result:saved", &saved);
    Ok(saved)
}

/// Keeps a project's plot layer in step with its plots and indicators.
///
/// Called by the Plots tab after an analysis, a rename, a delete or an
/// import. An existing layer is rewritten (or removed once the project has no
/// plots left), so Map Explorer → Hasil Analisis never shows stale plots or
/// indicators. A missing layer is only created when `create_if_missing` is
/// set. Resolves to the saved layer, or `None` when nothing was published.
/// Only this module's own layer id (`plots_<project>`) is touched.
#[tauri::command]
pub fn sync_plots_layer(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
    map_store: State<'_, crate::modules::module_03::MapStore>,
    project_id: Option<String>,
    create_if_missing: bool,
) -> Result<Option<LayerPayload>, CommandError> {
    use crate::modules::module_03::sp_result::sqlite_store;
    use tauri::Emitter;

    crate::modules::module_03::ortho_source::instance_lock::require_primary_instance()?;
    let PlotLayerInputs {
        rows,
        indicators,
        project,
    } = plot_layer_inputs(&state, project_id.as_deref())?;
    let layer_id = plot_layer_id(project_id.as_deref());
    let layer_exists = map_store.with_db(|conn| {
        Ok::<_, CommandError>(sqlite_store::get_saved_spatial_result(conn, &layer_id).is_ok())
    })?;

    match plot_layer_sync(rows.len(), layer_exists, create_if_missing) {
        LayerSync::Publish => {
            let payload = plot_layer_payload(
                project_id.as_deref(),
                Some(plot_layer_name(project.as_deref())),
                &rows,
                &indicators,
                chrono::Utc::now().to_rfc3339(),
            );
            let saved = map_store.with_db(|conn| {
                sqlite_store::save_spatial_result(conn, &payload).map(|()| payload)
            })?;
            let _ = app.emit("spatial_result:saved", &saved);
            Ok(Some(saved))
        }
        LayerSync::Remove => {
            map_store.with_db(|conn| sqlite_store::delete_saved_spatial_result(conn, &layer_id))?;
            let _ = app.emit(
                "spatial_result:deleted",
                serde_json::json!({ "id": layer_id }),
            );
            Ok(None)
        }
        LayerSync::Skip => Ok(None),
    }
}

/// Runs a plugin over selected plots using a georeferenced raster orthomosaic.
///
/// Clips the orthomosaic per plot and tiles large AOIs into 1024x1024 slices to prevent OOM,
/// runs the plugin subprocess sequentially per slice, aggregates the metrics,
/// and stores the indicators into `plot_indicator`.
#[tauri::command]
pub async fn analyse_plots_from_ortho(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
    map_store: State<'_, crate::modules::module_03::MapStore>,
    payload: crate::modules::module_09::ortho_analysis::AnalysePlotsOrthoPayload,
) -> Result<crate::modules::module_09::ortho_analysis::PlotAnalysisOutcome, CommandError> {
    crate::modules::module_09::ortho_analysis::analyse_plots_from_ortho_impl(
        &app, &state, &map_store, payload,
    )
    .await
}

/// Runs database and raster work off the main thread, which a sync command
/// would block.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| CommandError {
            code: "TASK_JOIN_ERROR".to_string(),
            message: format!("Plot analysis task failed: {error}"),
        })?
}

/// Lists stored plugin runs (`plugin_image_result`) with a vegetation mask
/// whose footprint overlaps at least one of the selected plots.
///
/// Takes the app handle rather than borrowed `State`s because the work runs
/// on a blocking thread: `AppState` and `SessionStore` are read there as
/// `tauri::State` through [`Manager::state`].
#[tauri::command]
pub async fn list_matching_plugin_results(
    app: tauri::AppHandle,
    plot_ids: Vec<String>,
    project_id: Option<String>,
) -> Result<Vec<MatchingPluginResult>, CommandError> {
    run_blocking(move || {
        let state = app.state::<crate::AppState>();
        let store = app.state::<SessionStore>();
        let conn = state.db.lock().map_err(|_| lock_error())?;
        Ok(list_matching_results(
            &conn,
            &store,
            &plot_ids,
            project_id.as_deref(),
        )?)
    })
    .await
}

/// Measures the selected plots on the vegetation mask of a stored plugin run
/// and saves their indicators, without running the plugin again.
#[tauri::command]
pub async fn analyse_plots_from_existing_result(
    app: tauri::AppHandle,
    plot_ids: Vec<String>,
    result_id: String,
) -> Result<crate::modules::module_09::ortho_analysis::PlotAnalysisOutcome, CommandError> {
    run_blocking(move || {
        let state = app.state::<crate::AppState>();
        let store = app.state::<SessionStore>();
        analyse_plots_from_existing_result_impl(&state.db, &store, &plot_ids, &result_id)
    })
    .await
}

/// Matches each selected plot to its own flight photo in `session_id`: the
/// analysis-ready photo whose footprint covers most of the plot, otherwise the
/// one with the nearest footprint (Flight Session source).
#[tauri::command]
pub async fn match_plot_photos(
    app: tauri::AppHandle,
    plot_ids: Vec<String>,
    session_id: String,
) -> Result<Vec<PlotPhotoMatch>, CommandError> {
    run_blocking(move || {
        let state = app.state::<crate::AppState>();
        let store = app.state::<SessionStore>();
        // Module 1 lists a session's images under this lock, so a photo move
        // cannot interleave with the read.
        let conn = state.db.lock().map_err(|_| lock_error())?;
        Ok(match_plot_photos_impl(
            &conn,
            &store,
            &plot_ids,
            &session_id,
        )?)
    })
    .await
}

/// The next mask-chaining step before running `plugin_id` on flight photo
/// `image_id`: the parameters that point it at a vegetation mask (stored or
/// made earlier in this run, listed in `produced`), or the producer plugin to
/// run on the photo first. A plugin without `consumes` rules gets no extra
/// parameters.
#[tauri::command]
pub async fn resolve_plot_mask_chain(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
    plugin_id: String,
    image_id: String,
    produced: Vec<ProducedRun>,
) -> Result<MaskChainStep, CommandError> {
    let (rules, enabled) = {
        let registry = state.plugins.read().await;
        let rules = registry
            .plugins
            .get(&plugin_id)
            .map(|bundle| bundle.manifest.consumes.clone())
            .ok_or_else(|| CommandError {
                code: "PLUGIN_NOT_FOUND".to_string(),
                message: format!("Plugin '{plugin_id}' is not installed"),
            })?;
        let enabled: HashSet<String> = registry
            .plugins
            .values()
            .filter(|bundle| bundle.enabled)
            .map(|bundle| bundle.manifest.metadata.id.clone())
            .collect();
        (rules, enabled)
    };
    run_blocking(move || {
        let state = app.state::<crate::AppState>();
        let conn = state.db.lock().map_err(|_| lock_error())?;
        Ok(resolve_mask_chain_impl(
            &conn, &rules, enabled, &image_id, &produced,
        )?)
    })
    .await
}
