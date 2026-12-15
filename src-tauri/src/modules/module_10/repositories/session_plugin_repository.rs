#![allow(dead_code)]

//! Repository helpers reading Module 1.4 sessions/images, Module 2 plugin results,
//! and Module 9 plot indicators from SQLite.

use rusqlite::Connection;
use uuid::Uuid;

use crate::models::{Image, Session, SessionStatus};
use crate::modules::module_01::SessionStore;
use crate::modules::module_09::{
    indicators::{self as plot_indicators, IndicatorRecord},
    plots::{self as plot_store, PlotRecord},
};
use crate::modules::module_10::errors::storage_err;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store::{self, ImagePluginResult};

/// Loads a session together with its images via Module 1's ORM [`SessionStore`]. Impure.
pub fn load_session_with_images(
    store: &SessionStore,
    session_id: Uuid,
) -> Result<(Session, Vec<Image>), CommandError> {
    let session = store.get_session(session_id)?;
    let images = store.get_images_by_session(session_id)?;
    Ok((session, images))
}

/// Loads two sessions and verifies they belong to the same project. Impure.
pub fn load_verified_session_pair(
    store: &SessionStore,
    before_session_id: Uuid,
    after_session_id: Uuid,
) -> Result<(String, Vec<Image>, Vec<Image>), CommandError> {
    let (before_session, before_images) = load_session_with_images(store, before_session_id)?;
    let (after_session, after_images) = load_session_with_images(store, after_session_id)?;
    if before_session.project_id != after_session.project_id {
        return Err(CommandError {
            code: "TEMPORAL_SESSION_MISMATCH".to_string(),
            message: "Both sessions must belong to the same project.".to_string(),
        });
    }
    Ok((
        before_session.project_id.to_string(),
        before_images,
        after_images,
    ))
}

/// Lists active sessions of a project with their images via Module 1's ORM [`SessionStore`]. Impure.
pub fn list_active_project_sessions(
    store: &SessionStore,
    project_id: Uuid,
) -> Result<Vec<(Uuid, String, Vec<Image>)>, CommandError> {
    store
        .get_sessions_by_project(project_id)?
        .into_iter()
        .filter(|session| session.status == SessionStatus::Active)
        .map(|session| {
            let images = store.get_images_by_session(session.id)?;
            Ok((session.id, session.name, images))
        })
        .collect()
}

/// Loads specific selected sessions belonging to `project_id` with their images via Module 1's ORM [`SessionStore`]. Impure.
pub fn list_selected_project_sessions(
    store: &SessionStore,
    project_id: Uuid,
    session_ids: &[Uuid],
) -> Result<Vec<(Uuid, String, Vec<Image>)>, CommandError> {
    if session_ids.is_empty() {
        return Ok(Vec::new());
    }
    store
        .get_sessions_by_project(project_id)?
        .into_iter()
        .filter(|session| session_ids.contains(&session.id))
        .map(|session| {
            let images = store.get_images_by_session(session.id)?;
            Ok((session.id, session.name, images))
        })
        .collect()
}

/// Loads all stored plugin results for a single representative `image_id`. Impure.
pub fn load_image_plugin_runs(
    conn: &Connection,
    image_id: Uuid,
) -> Result<Vec<ImagePluginResult>, CommandError> {
    result_store::latest_for_image(conn, &image_id.to_string()).map_err(storage_err)
}

/// Loads a specific plugin result strictly keyed by `(image_id, plugin_id)`. Impure.
pub fn load_plugin_run_for_image(
    conn: &Connection,
    image_id: Uuid,
    plugin_id: &str,
) -> Result<Option<ImagePluginResult>, CommandError> {
    let runs = load_image_plugin_runs(conn, image_id)?;
    Ok(runs.into_iter().find(|run| run.plugin_id == plugin_id))
}

/// Loads project plots and indicators (Module 9 context). Impure.
pub fn load_project_plot_context(
    conn: &Connection,
    project_id: &str,
) -> (Vec<PlotRecord>, Vec<IndicatorRecord>) {
    let plots = plot_store::list_plots(conn, Some(project_id)).unwrap_or_default();
    let indicators =
        plot_indicators::list_indicators(conn, None, Some(project_id)).unwrap_or_default();
    (plots, indicators)
}
