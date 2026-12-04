#![allow(dead_code)]

//! Repository helpers reading Module 1.4 sessions/images, Module 2 plugin results,
//! and Module 9 plot indicators from SQLite.

use rusqlite::Connection;
use uuid::Uuid;

use crate::models::{Image, Session};
use crate::modules::module_01::flight_session;
use crate::modules::module_09::{
    indicators::{self as plot_indicators, IndicatorRecord},
    plots::{self as plot_store, PlotRecord},
};
use crate::modules::module_10::errors::storage_err;
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store::{self, ImagePluginResult};

/// Loads a session together with its images. Impure.
pub fn load_session_with_images(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(Session, Vec<Image>), CommandError> {
    let session = flight_session::get_session(conn, session_id)?;
    let images = flight_session::get_images_by_session(conn, session_id)?;
    Ok((session, images))
}

/// Loads two sessions and verifies they belong to the same project. Impure.
pub fn load_verified_session_pair(
    conn: &Connection,
    before_session_id: Uuid,
    after_session_id: Uuid,
) -> Result<(String, Vec<Image>, Vec<Image>), CommandError> {
    let (before_session, before_images) = load_session_with_images(conn, before_session_id)?;
    let (after_session, after_images) = load_session_with_images(conn, after_session_id)?;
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

/// Lists active sessions of a project with their images using a parameterized query. Impure.
pub fn list_active_project_sessions(
    conn: &Connection,
    project_id: Uuid,
) -> Result<Vec<(Uuid, String, Vec<Image>)>, CommandError> {
    let mut stmt = conn
        .prepare("SELECT id, name FROM session WHERE project_id = ?1 AND status = 'active'")
        .map_err(storage_err)?;
    let rows: Vec<(Uuid, String)> = stmt
        .query_map([project_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let name: String = row.get(1)?;
            Ok((id_str, name))
        })
        .map_err(storage_err)?
        .filter_map(|row| {
            let (id_str, name) = row.ok()?;
            let id = Uuid::parse_str(&id_str).ok()?;
            Some((id, name))
        })
        .collect();

    let mut sessions = Vec::with_capacity(rows.len());
    for (sess_id, sess_name) in rows {
        let images = flight_session::get_images_by_session(conn, sess_id)?;
        sessions.push((sess_id, sess_name, images));
    }
    Ok(sessions)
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
