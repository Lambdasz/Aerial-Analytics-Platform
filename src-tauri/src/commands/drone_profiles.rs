//! Thin `#[tauri::command]` wrappers for drone metadata profiles (Module 1).
//!
//! The recipe language and its checks live in
//! [`crate::modules::module_01::drone_recipe`]; storage in
//! [`crate::modules::module_01::drone_profile_store`].

use std::path::Path;

use tauri::Manager;
use uuid::Uuid;

use serde::{Deserialize, Serialize};

use crate::models::drone_profile::{
    ApplyProfilesReport, CheckStatus, ContributorKind, DroneContribution, DroneProfile,
    DroneProfileSource, RawTags, RecipeError, RecipePreview, SessionDrone, ValidationStats,
};
use crate::modules::module_01::drone_profile_io::{self as profile_io, DroneIoError};
use crate::modules::module_01::drone_profile_store::{self as store, DroneProfileError};
use crate::modules::module_01::drone_prompt::{build_feedback_yaml, FeedbackProblem};
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::metadata_extractor;
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::error::CommandError;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> CommandError {
    SessionError::LockPoisoned(e.to_string()).into()
}

fn db_err(e: rusqlite::Error) -> CommandError {
    SessionError::Db(e).into()
}

fn join_err(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("the background task stopped unexpectedly: {e}"),
    }
}

fn io_err(err: DroneIoError) -> CommandError {
    let coded = |code: &str, err: &DroneIoError| CommandError {
        code: code.to_string(),
        message: err.to_string(),
    };
    match err {
        DroneIoError::Recipe(err) => recipe_err(err),
        DroneIoError::Session(err) => err.into(),
        DroneIoError::Contribution(_) => coded("CONTRIBUTOR_NAME_REQUIRED", &err),
        DroneIoError::ProfileNotFound(_) => coded("DRONE_PROFILE_NOT_FOUND", &err),
        DroneIoError::NoSamples { .. } => coded("NO_READABLE_IMAGES", &err),
    }
}

fn recipe_err(err: RecipeError) -> CommandError {
    let message = match err.step {
        Some(step) => format!("step {step}: {}", err.message),
        None => err.message,
    };
    CommandError {
        code: err.code.as_str().to_string(),
        message,
    }
}

/// Lists every stored drone profile.
#[tauri::command]
pub fn list_drone_profiles(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<DroneProfile>, CommandError> {
    list_drone_profiles_impl(&state)
}

/// Testable core of [`list_drone_profiles`].
pub(crate) fn list_drone_profiles_impl(
    state: &AppState,
) -> Result<Vec<DroneProfile>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    store::list_profiles(&conn).map_err(db_err)
}

/// Validates recipe YAML and stores it as this user's profile, replacing
/// the profile of the same drone.
///
/// # Errors
///
/// The recipe's code (`INVALID_YAML`, `INVALID_RECIPE`, …) when it is
/// refused; nothing is stored then.
#[tauri::command]
pub fn save_drone_profile(
    state: tauri::State<'_, AppState>,
    recipe_yaml: String,
) -> Result<DroneProfile, CommandError> {
    save_drone_profile_impl(&state, &recipe_yaml)
}

/// Testable core of [`save_drone_profile`].
pub(crate) fn save_drone_profile_impl(
    state: &AppState,
    recipe_yaml: &str,
) -> Result<DroneProfile, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    let now = chrono::Utc::now().to_rfc3339();
    store::save_profile(
        &conn,
        recipe_yaml,
        DroneProfileSource::User,
        &Uuid::new_v4().to_string(),
        &now,
    )
    .map_err(|err| match err {
        DroneProfileError::Recipe(err) => recipe_err(err),
        DroneProfileError::Db(err) => db_err(err),
    })
}

/// Deletes one drone profile; `false` when it did not exist.
#[tauri::command]
pub fn delete_drone_profile(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<bool, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    store::delete_profile(&conn, &id).map_err(db_err)
}

/// Reads every EXIF and XMP tag of a stored image as text, including GPS.
///
/// # Errors
///
/// `IMAGE_NOT_FOUND` for an unknown id, and the extractor's codes when the
/// file cannot be read.
#[tauri::command]
pub async fn get_image_raw_tags(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    image_id: Uuid,
) -> Result<RawTags, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        get_image_raw_tags_impl(&app, &handle.state::<SessionStore>(), image_id)
    })
    .await
    .map_err(join_err)?
}

/// Testable core of [`get_image_raw_tags`].
pub(crate) fn get_image_raw_tags_impl(
    state: &AppState,
    session_store: &SessionStore,
    image_id: Uuid,
) -> Result<RawTags, CommandError> {
    let path = {
        let _guard = state.db.lock().map_err(lock_err)?;
        session_store.get_image(image_id)?.file_path
    };
    Ok(metadata_extractor::read_raw_tags(Path::new(&path))?)
}

/// Lists the drones (make and model) of a session's images, with how many
/// images lack telemetry and the stored profile of each.
#[tauri::command]
pub fn list_session_drones(
    state: tauri::State<'_, AppState>,
    session_store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
) -> Result<Vec<SessionDrone>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    profile_io::list_session_drones(&conn, &session_store, session_id).map_err(io_err)
}

/// Builds the YAML request a user pastes into an external LLM, from up to
/// three images of the drone. Position, serial and owner values are
/// redacted.
#[tauri::command]
pub async fn build_drone_prompt(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    session_id: Uuid,
    make: String,
    model: String,
) -> Result<String, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::build_session_prompt(
            &app.db,
            &handle.state::<SessionStore>(),
            session_id,
            &make,
            &model,
        )
        .map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// Builds the follow-up YAML for an LLM after a refused or flagged recipe.
#[tauri::command]
pub fn build_drone_feedback(problems: Vec<FeedbackProblem>, previous_recipe: String) -> String {
    build_feedback_yaml(&problems, &previous_recipe)
}

/// Dry run: applies recipe YAML to the session's images of its drone and
/// runs the plausibility checks. Nothing is stored.
#[tauri::command]
pub async fn preview_drone_recipe(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    session_id: Uuid,
    recipe_yaml: String,
) -> Result<RecipePreview, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::preview_recipe(
            &app.db,
            &handle.state::<SessionStore>(),
            session_id,
            &recipe_yaml,
        )
        .map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// Re-applies stored profiles to a session's images and updates their
/// heading, altitudes, focal lengths and GSD.
#[tauri::command]
pub async fn apply_drone_profiles_to_session(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    session_id: Uuid,
) -> Result<ApplyProfilesReport, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::apply_profiles_to_session(&app.db, &handle.state::<SessionStore>(), session_id)
            .map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// How a contributor chose to be credited, as sent by the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionRequest {
    /// Session whose images give the tag names.
    pub session_id: Uuid,
    /// Profile to share.
    pub profile_id: String,
    /// Credit choice.
    pub contributor_kind: ContributorKind,
    /// Typed name or pseudonym.
    pub contributor_name: Option<String>,
    /// Numbers from the dry run.
    pub stats: ValidationStats,
}

/// The exact payload a contribution would send, and the cleaned credit.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionPreview {
    /// `aap-drone-contribution/v1` YAML.
    pub payload_yaml: String,
    /// Cleaned name, `None` when anonymous.
    pub credit: Option<String>,
}

/// Shows exactly what a contribution would send, without storing it.
#[tauri::command]
pub async fn build_drone_contribution(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    request: ContributionRequest,
) -> Result<ContributionPreview, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::build_contribution(
            &app.db,
            &handle.state::<SessionStore>(),
            request.session_id,
            &request.profile_id,
            request.contributor_kind,
            request.contributor_name.as_deref(),
            &request.stats,
        )
        .map(|(payload_yaml, credit)| ContributionPreview {
            payload_yaml,
            credit,
        })
        .map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// Queues a contribution to be sent to the community profile list later.
/// Refused when the dry run `status` is `fail`.
#[tauri::command]
pub async fn queue_drone_contribution(
    handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    request: ContributionRequest,
    status: CheckStatus,
) -> Result<DroneContribution, CommandError> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::queue_session_contribution(
            &app.db,
            &handle.state::<SessionStore>(),
            request.session_id,
            &request.profile_id,
            request.contributor_kind,
            request.contributor_name.as_deref(),
            &request.stats,
            status,
            &chrono::Utc::now().to_rfc3339(),
        )
        .map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// Lists queued contributions, newest first.
#[tauri::command]
pub fn list_drone_contributions(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<DroneContribution>, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    store::list_contributions(&conn).map_err(db_err)
}

/// Deletes one queued contribution; `false` when it did not exist.
#[tauri::command]
pub fn delete_drone_contribution(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<bool, CommandError> {
    let conn = state.db.lock().map_err(lock_err)?;
    store::delete_contribution(&conn, &id).map_err(db_err)
}
