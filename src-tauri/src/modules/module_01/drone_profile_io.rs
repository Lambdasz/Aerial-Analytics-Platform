//! Session-level drone profile work (imperative shell).
//!
//! Reads a session's images and their files, then hands everything to the
//! pure cores: [`super::drone_prompt`] (the LLM request),
//! [`super::drone_recipe`] (apply), [`super::drone_checks`] (dry run) and
//! [`super::drone_contribution`] (share). The database lock is held only
//! to list rows and to write one row, never while a file is read.

use std::collections::BTreeMap;
use std::path::Path;

use uuid::Uuid;

use super::drone_checks::{run_checks, worst_status, CheckSample};
use super::drone_contribution::{build_contribution_yaml, contributor_credit, ContributionError};
use super::drone_prompt::build_prompt_yaml;
use super::drone_recipe::{
    apply_recipe, identity_key, parse_recipe, recipe_to_yaml, select_profile, FIRMWARE_TAG,
};
use super::error::SessionError;
use super::metadata_extractor::extract_with_raw_tags;
use super::orm::SessionStore;
use crate::models::drone_profile::{
    ApplyProfilesReport, CheckStatus, ContributorKind, DroneContribution, DroneIdentity, NoteCount,
    RawTags, RecipeError, RecipePreview, SessionDrone, ValidationStats,
};
use crate::models::{Image, ImageMetadata};

/// Images sampled for an LLM request.
const PROMPT_SAMPLES: usize = 3;
/// Images tried in a dry run.
const PREVIEW_SAMPLES: usize = 200;

/// Why session-level profile work failed.
#[derive(Debug, thiserror::Error)]
pub enum DroneIoError {
    /// The recipe is invalid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// Session or database failure.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// The contributor choice is unusable.
    #[error(transparent)]
    Contribution(#[from] ContributionError),
    /// No profile has this id.
    #[error("drone profile '{0}' not found")]
    ProfileNotFound(String),
    /// No image of the session could be read for this drone.
    #[error("no readable image of {make} {model} in this session")]
    NoSamples {
        /// EXIF make.
        make: String,
        /// EXIF model.
        model: String,
    },
}

fn same_drone(image: &Image, make_key: &str, model_key: &str) -> bool {
    image.make.as_deref().map(identity_key).as_deref() == Some(make_key)
        && image.camera_model.as_deref().map(identity_key).as_deref() == Some(model_key)
}

/// Up to `limit` items spread evenly over `items`, first and last included.
fn spread<T: Clone>(items: &[T], limit: usize) -> Vec<T> {
    if items.len() <= limit || limit == 0 {
        return items.to_vec();
    }
    if limit == 1 {
        return vec![items[0].clone()];
    }
    (0..limit)
        .map(|i| items[i * (items.len() - 1) / (limit - 1)].clone())
        .collect()
}

/// Reads metadata and raw tags of each image's file, skipping unreadable ones.
fn read_files(images: &[Image]) -> Vec<(Image, RawTags, ImageMetadata)> {
    images
        .iter()
        .filter_map(|image| {
            extract_with_raw_tags(Path::new(&image.file_path))
                .ok()
                .map(|(metadata, tags, _)| (image.clone(), tags, metadata))
        })
        .collect()
}

/// Groups a session's images by drone (make and model), with how many lack
/// heading, relative altitude or GSD, and the stored profile if any.
///
/// # Errors
///
/// Database failures.
pub fn list_session_drones(
    store: &SessionStore,
    session_id: Uuid,
) -> Result<Vec<SessionDrone>, DroneIoError> {
    let images = store.get_images_by_session(session_id)?;
    let profiles = store.list_drone_profiles()?;
    let groups = images
        .iter()
        .filter_map(|image| {
            image
                .make
                .as_deref()
                .zip(image.camera_model.as_deref())
                .map(|(make, model)| (image, make, model))
        })
        .fold(
            BTreeMap::<(String, String), SessionDrone>::new(),
            |mut acc, (image, make, model)| {
                let key = (identity_key(make), identity_key(model));
                let entry = acc.entry(key.clone()).or_insert_with(|| SessionDrone {
                    make: make.to_string(),
                    model: model.to_string(),
                    image_count: 0,
                    missing_heading: 0,
                    missing_relative_altitude: 0,
                    missing_gsd: 0,
                    profile: profiles
                        .iter()
                        .filter(|p| {
                            identity_key(&p.make) == key.0 && identity_key(&p.model) == key.1
                        })
                        .min_by_key(|p| p.firmware.is_some())
                        .cloned(),
                });
                entry.image_count += 1;
                entry.missing_heading += usize::from(image.heading_deg.is_none());
                entry.missing_relative_altitude += usize::from(image.relative_altitude_m.is_none());
                entry.missing_gsd += usize::from(image.gsd_m.is_none());
                acc
            },
        );
    Ok(groups.into_values().collect())
}

fn drone_images(
    store: &SessionStore,
    session_id: Uuid,
    make: &str,
    model: &str,
) -> Result<Vec<Image>, DroneIoError> {
    let (make_key, model_key) = (identity_key(make), identity_key(model));
    Ok(store
        .get_images_by_session(session_id)?
        .into_iter()
        .filter(|image| same_drone(image, &make_key, &model_key))
        .collect())
}

/// The YAML request for an external LLM, from up to three images of one
/// drone (first, middle and last).
///
/// # Errors
///
/// [`DroneIoError::NoSamples`] when no image of the drone can be read.
pub fn build_session_prompt(
    store: &SessionStore,
    session_id: Uuid,
    make: &str,
    model: &str,
) -> Result<String, DroneIoError> {
    let images = drone_images(store, session_id, make, model)?;
    let samples: Vec<(RawTags, ImageMetadata)> = read_files(&spread(&images, PROMPT_SAMPLES))
        .into_iter()
        .map(|(_, tags, metadata)| (tags, metadata))
        .collect();
    if samples.is_empty() {
        return Err(DroneIoError::NoSamples {
            make: make.to_string(),
            model: model.to_string(),
        });
    }
    let identity = DroneIdentity {
        make: make.to_string(),
        model: model.to_string(),
        firmware: None,
    };
    Ok(build_prompt_yaml(&identity, &samples))
}

fn firmware_matches(firmware_key: &str, tags: &RawTags) -> bool {
    firmware_key.is_empty()
        || tags
            .get(FIRMWARE_TAG)
            .is_some_and(|software| identity_key(software) == firmware_key)
}

/// Dry run: applies recipe text to the session's images of its drone and
/// runs the checks. Nothing is stored.
///
/// # Errors
///
/// [`DroneIoError::Recipe`] when the recipe is invalid; database failures.
pub fn preview_recipe(
    store: &SessionStore,
    session_id: Uuid,
    recipe_text: &str,
) -> Result<RecipePreview, DroneIoError> {
    let doc = parse_recipe(recipe_text)?;
    let recipe_yaml = recipe_to_yaml(&doc)?;
    let images = drone_images(store, session_id, &doc.drone.make, &doc.drone.model)?;
    let firmware_key = doc
        .drone
        .firmware
        .as_deref()
        .map(identity_key)
        .unwrap_or_default();
    let read: Vec<_> = read_files(&spread(&images, PREVIEW_SAMPLES))
        .into_iter()
        .filter(|(_, tags, _)| firmware_matches(&firmware_key, tags))
        .collect();
    // A firmware-pinned recipe only matches some images; without a pin,
    // every image of the drone does.
    let matched = if firmware_key.is_empty() {
        images.len()
    } else {
        read.len()
    };
    let (samples, note_counts) = read.iter().fold(
        (
            Vec::with_capacity(read.len()),
            BTreeMap::<(usize, String, String), NoteCount>::new(),
        ),
        |(mut samples, counts), (_, tags, before)| {
            let outcome = apply_recipe(&doc.recipe, tags, before);
            let next_counts = outcome.notes.iter().fold(counts, |mut acc, note| {
                acc.entry((note.step, format!("{:?}", note.code), note.detail.clone()))
                    .or_insert_with(|| NoteCount {
                        step: note.step,
                        code: note.code,
                        detail: note.detail.clone(),
                        images: 0,
                    })
                    .images += 1;
                acc
            });
            samples.push(CheckSample {
                before: before.clone(),
                after: outcome.metadata,
                notes: outcome.notes.len(),
            });
            (samples, next_counts)
        },
    );
    let report = run_checks(matched, &samples);
    Ok(RecipePreview {
        recipe_yaml,
        status: worst_status(&report.checks),
        matched_images: matched,
        sampled_images: samples.len(),
        checks: report.checks,
        notes: note_counts.into_values().collect(),
        footprints: report.footprints,
        stats: report.stats,
    })
}

/// Fills `after`'s empty geometry fields from the stored row, so a value
/// the import took from a paired DNG is not lost by re-reading one file.
fn merge_with_row(after: ImageMetadata, row: &Image) -> ImageMetadata {
    ImageMetadata {
        gps_altitude_m: after.gps_altitude_m.or(row.gps_altitude_m),
        heading_deg: after.heading_deg.or(row.heading_deg),
        relative_altitude_m: after.relative_altitude_m.or(row.relative_altitude_m),
        focal_length_mm: after
            .focal_length_mm
            .or(row.focal_length_mm.map(|v| v as f32)),
        focal_length_35mm: after.focal_length_35mm.or(row.focal_length_35mm),
        width: after.width.or(row.width),
        height: after.height.or(row.height),
        ..after
    }
}

/// Re-reads every session image that has a matching profile, applies it and
/// updates the row's heading, altitudes, focal lengths and GSD. Images
/// without a profile are not read.
///
/// Re-running is safe: each run starts again from the file. A field the new
/// recipe no longer fills keeps its stored value.
///
/// # Errors
///
/// Database failures listing the images. A failed single update is logged
/// and counted as unreadable.
pub fn apply_profiles_to_session(
    store: &SessionStore,
    session_id: Uuid,
) -> Result<ApplyProfilesReport, DroneIoError> {
    let images = store.get_images_by_session(session_id)?;
    let profiles = store.load_prepared_drone_profiles();

    enum ApplyOutcome {
        Updated,
        Unreadable,
        Unmatched,
    }

    let report = images
        .iter()
        .map(|image| {
            // Only images of a drone that has some profile are read; the exact
            // profile (firmware pin) is chosen once the file's tags are known.
            let make_key = image.make.as_deref().map(identity_key);
            let model_key = image.camera_model.as_deref().map(identity_key);
            let has_candidate = profiles.iter().any(|p| {
                Some(&p.make_key) == make_key.as_ref() && Some(&p.model_key) == model_key.as_ref()
            });
            if !has_candidate {
                return ApplyOutcome::Unmatched;
            }
            let Ok((metadata, tags, _)) = extract_with_raw_tags(Path::new(&image.file_path)) else {
                return ApplyOutcome::Unreadable;
            };
            let firmware = tags.get(FIRMWARE_TAG).map(String::as_str);
            let Some(profile) = select_profile(
                &profiles,
                metadata.make.as_deref().or(image.make.as_deref()),
                metadata
                    .camera_model_name
                    .as_deref()
                    .or(image.camera_model.as_deref()),
                firmware,
            ) else {
                return ApplyOutcome::Unmatched;
            };
            let after = apply_recipe(&profile.steps, &tags, &metadata).metadata;
            let merged = merge_with_row(after, image);
            match store.update_image_geometry(image.id, &merged) {
                Ok(()) => ApplyOutcome::Updated,
                Err(err) => {
                    eprintln!(
                        "warning: drone profile not applied to image {}: {err}",
                        image.id
                    );
                    ApplyOutcome::Unreadable
                }
            }
        })
        .fold(
            ApplyProfilesReport::default(),
            |report, outcome| match outcome {
                ApplyOutcome::Updated => ApplyProfilesReport {
                    updated: report.updated + 1,
                    ..report
                },
                ApplyOutcome::Unreadable => ApplyProfilesReport {
                    unreadable: report.unreadable + 1,
                    ..report
                },
                ApplyOutcome::Unmatched => ApplyProfilesReport {
                    unmatched: report.unmatched + 1,
                    ..report
                },
            },
        );
    Ok(report)
}

/// What a contribution of a stored profile would send, plus the cleaned
/// credit. Tag names come from the session's images of the drone.
///
/// # Errors
///
/// [`DroneIoError::ProfileNotFound`], [`DroneIoError::Contribution`] for
/// an unusable name, database failures.
pub fn build_contribution(
    store: &SessionStore,
    session_id: Uuid,
    profile_id: &str,
    kind: ContributorKind,
    name: Option<&str>,
    stats: &ValidationStats,
) -> Result<(String, Option<String>), DroneIoError> {
    let credit = contributor_credit(kind, name)?;
    let profile = store
        .get_drone_profile(profile_id)?
        .ok_or_else(|| DroneIoError::ProfileNotFound(profile_id.to_string()))?;
    let doc = parse_recipe(&profile.recipe_yaml)?;
    let images = drone_images(store, session_id, &doc.drone.make, &doc.drone.model)?;
    let tag_names: Vec<String> = read_files(&spread(&images, PROMPT_SAMPLES))
        .into_iter()
        .flat_map(|(_, tags, _)| tags.into_keys())
        .collect();
    let yaml = build_contribution_yaml(&doc, &tag_names, stats, kind, credit.as_deref());
    Ok((yaml, credit))
}

/// Builds a contribution and stores it as `queued`.
///
/// Only a recipe whose dry run did not fail may be shared: the caller
/// passes the dry run's `status`.
///
/// # Errors
///
/// As [`build_contribution`]; [`DroneIoError::Recipe`] with
/// `INVALID_VALUE` when `status` is [`CheckStatus::Fail`].
#[allow(clippy::too_many_arguments)]
pub fn queue_session_contribution(
    store: &SessionStore,
    session_id: Uuid,
    profile_id: &str,
    kind: ContributorKind,
    name: Option<&str>,
    stats: &ValidationStats,
    status: CheckStatus,
    now: &str,
) -> Result<DroneContribution, DroneIoError> {
    if status == CheckStatus::Fail {
        return Err(RecipeError {
            code: crate::models::drone_profile::RecipeErrorCode::InvalidValue,
            message: "a recipe that fails the checks cannot be shared".into(),
            step: None,
        }
        .into());
    }
    let (payload_yaml, credit) =
        build_contribution(store, session_id, profile_id, kind, name, stats)?;
    let contribution = DroneContribution {
        id: Uuid::new_v4().to_string(),
        profile_id: profile_id.to_string(),
        payload_yaml,
        contributor_kind: kind,
        contributor_name: credit,
        status: "queued".to_string(),
        created_at: now.to_string(),
    };
    store.queue_drone_contribution(&contribution)?;
    Ok(contribution)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_keeps_ends_and_count() {
        let items: Vec<u32> = (0..10).collect();
        assert_eq!(spread(&items, 3), vec![0, 4, 9]);
        assert_eq!(spread(&items, 1), vec![0]);
        assert_eq!(spread(&items, 20), items);
        assert_eq!(spread::<u32>(&[], 3), Vec::<u32>::new());
    }
}
