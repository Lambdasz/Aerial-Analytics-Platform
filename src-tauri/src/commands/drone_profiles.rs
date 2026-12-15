//! Thin `#[tauri::command]` wrappers for drone metadata profiles (Module 1).
//!
//! The recipe language and its checks live in
//! [`crate::modules::module_01::drone_recipe`]; storage in
//! [`crate::modules::module_01::orm::SessionStore`].

use std::path::Path;

use uuid::Uuid;

use serde::{Deserialize, Serialize};

use crate::models::drone_profile::{
    ApplyProfilesReport, CheckStatus, ContributorKind, DroneContribution, DroneProfile,
    DroneProfileSource, RawTags, RecipeError, RecipePreview, SessionDrone, ValidationStats,
};
use crate::modules::module_01::drone_profile_io::{self as profile_io, DroneIoError};
use crate::modules::module_01::drone_profile_store::DroneProfileError;
use crate::modules::module_01::drone_prompt::{build_feedback_yaml, FeedbackProblem};
use crate::modules::module_01::metadata_extractor;
use crate::modules::module_01::orm::SessionStore;
use crate::plugin_manager::error::CommandError;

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
    store: tauri::State<'_, SessionStore>,
) -> Result<Vec<DroneProfile>, CommandError> {
    list_drone_profiles_impl(&store)
}

/// Testable core of [`list_drone_profiles`].
pub(crate) fn list_drone_profiles_impl(
    store: &SessionStore,
) -> Result<Vec<DroneProfile>, CommandError> {
    Ok(store.list_drone_profiles()?)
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
    store: tauri::State<'_, SessionStore>,
    recipe_yaml: String,
) -> Result<DroneProfile, CommandError> {
    save_drone_profile_impl(&store, &recipe_yaml)
}

/// Testable core of [`save_drone_profile`].
pub(crate) fn save_drone_profile_impl(
    store: &SessionStore,
    recipe_yaml: &str,
) -> Result<DroneProfile, CommandError> {
    let now = chrono::Utc::now().to_rfc3339();
    store
        .save_drone_profile(
            recipe_yaml,
            DroneProfileSource::User,
            &Uuid::new_v4().to_string(),
            &now,
        )
        .map_err(|err| match err {
            DroneProfileError::Recipe(err) => recipe_err(err),
            DroneProfileError::Db(err) => err.into(),
        })
}

/// Deletes one drone profile; `false` when it did not exist.
#[tauri::command]
pub fn delete_drone_profile(
    store: tauri::State<'_, SessionStore>,
    id: String,
) -> Result<bool, CommandError> {
    Ok(store.delete_drone_profile(&id)?)
}

/// Reads every EXIF and XMP tag of a stored image as text, including GPS.
///
/// # Errors
///
/// `IMAGE_NOT_FOUND` for an unknown id, and the extractor's codes when the
/// file cannot be read.
#[tauri::command]
pub async fn get_image_raw_tags(
    store: tauri::State<'_, SessionStore>,
    image_id: Uuid,
) -> Result<RawTags, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_image_raw_tags_impl(&store, image_id))
        .await
        .map_err(join_err)?
}

/// Testable core of [`get_image_raw_tags`].
pub(crate) fn get_image_raw_tags_impl(
    store: &SessionStore,
    image_id: Uuid,
) -> Result<RawTags, CommandError> {
    let path = store.get_image(image_id)?.file_path;
    Ok(metadata_extractor::read_raw_tags(Path::new(&path))?)
}

/// Lists the drones (make and model) of a session's images, with how many
/// images lack telemetry and the stored profile of each.
#[tauri::command]
pub fn list_session_drones(
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
) -> Result<Vec<SessionDrone>, CommandError> {
    profile_io::list_session_drones(&store, session_id).map_err(io_err)
}

/// Builds the YAML request a user pastes into an external LLM, from up to
/// three images of the drone. Position, serial and owner values are
/// redacted.
#[tauri::command]
pub async fn build_drone_prompt(
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
    make: String,
    model: String,
) -> Result<String, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::build_session_prompt(&store, session_id, &make, &model).map_err(io_err)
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
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
    recipe_yaml: String,
) -> Result<RecipePreview, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::preview_recipe(&store, session_id, &recipe_yaml).map_err(io_err)
    })
    .await
    .map_err(join_err)?
}

/// Re-applies stored profiles to a session's images and updates their
/// heading, altitudes, focal lengths and GSD.
#[tauri::command]
pub async fn apply_drone_profiles_to_session(
    store: tauri::State<'_, SessionStore>,
    session_id: Uuid,
) -> Result<ApplyProfilesReport, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::apply_profiles_to_session(&store, session_id).map_err(io_err)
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
    store: tauri::State<'_, SessionStore>,
    request: ContributionRequest,
) -> Result<ContributionPreview, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::build_contribution(
            &store,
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
    store: tauri::State<'_, SessionStore>,
    request: ContributionRequest,
    status: CheckStatus,
) -> Result<DroneContribution, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        profile_io::queue_session_contribution(
            &store,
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
    store: tauri::State<'_, SessionStore>,
) -> Result<Vec<DroneContribution>, CommandError> {
    Ok(store.list_drone_contributions()?)
}

/// Deletes one queued contribution; `false` when it did not exist.
#[tauri::command]
pub fn delete_drone_contribution(
    store: tauri::State<'_, SessionStore>,
    id: String,
) -> Result<bool, CommandError> {
    Ok(store.delete_drone_contribution(&id)?)
}
