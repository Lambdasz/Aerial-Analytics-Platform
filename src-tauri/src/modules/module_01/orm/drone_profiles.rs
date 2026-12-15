//! Diesel ORM queries for `drone_profile`, `drone_contribution`, and
//! profile-applied image geometry updates.

use diesel::prelude::*;
use uuid::Uuid;

use super::models::{
    DroneProfileChangeset, ImageGeometryChangeset, NewDroneContribution, NewDroneProfile,
    StoredDroneContribution, StoredDroneProfile,
};
use super::schema::{drone_contribution, drone_profile, image};
use super::SessionStore;
use crate::models::drone_profile::{
    DroneContribution, DroneProfile, DroneProfileSource, RecipeDocument,
};
use crate::models::ImageMetadata;
use crate::modules::module_01::camera_heading::camera_heading_deg;
use crate::modules::module_01::drone_profile_store::DroneProfileError;
use crate::modules::module_01::drone_recipe::{
    identity_key, parse_recipe, prepare_profile, recipe_to_yaml, PreparedProfile,
};
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::gsd::{estimate_gsd, GsdInput, GSD_UNAVAILABLE};

fn identity_keys(doc: &RecipeDocument) -> (String, String, String) {
    (
        identity_key(&doc.drone.make),
        identity_key(&doc.drone.model),
        doc.drone
            .firmware
            .as_deref()
            .map(identity_key)
            .unwrap_or_default(),
    )
}

impl SessionStore {
    /// Lists every stored drone profile ordered by make, model, and firmware.
    pub(crate) fn list_drone_profiles(&self) -> Result<Vec<DroneProfile>, SessionError> {
        self.with_db(|db| {
            Ok(drone_profile::table
                .order((
                    drone_profile::make_key.asc(),
                    drone_profile::model_key.asc(),
                    drone_profile::firmware_key.asc(),
                ))
                .select(StoredDroneProfile::as_select())
                .load(db)?
                .into_iter()
                .map(StoredDroneProfile::into_model)
                .collect())
        })
    }

    /// Validates recipe text and stores it, replacing any existing profile with
    /// the same `(make_key, model_key, firmware_key)` identity while preserving
    /// its original `id` and `created_at`.
    pub(crate) fn save_drone_profile(
        &self,
        recipe_text: &str,
        source: DroneProfileSource,
        new_id: &str,
        now: &str,
    ) -> Result<DroneProfile, DroneProfileError> {
        let doc = parse_recipe(recipe_text)?;
        let yaml = recipe_to_yaml(&doc)?;
        let (make_key, model_key, firmware_key) = identity_keys(&doc);
        let source_str = source.as_str();
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let existing_id: Option<String> = drone_profile::table
                    .filter(drone_profile::make_key.eq(&make_key))
                    .filter(drone_profile::model_key.eq(&model_key))
                    .filter(drone_profile::firmware_key.eq(&firmware_key))
                    .select(drone_profile::id)
                    .first(db)
                    .optional()?;
                let id = existing_id.unwrap_or_else(|| new_id.to_string());
                diesel::insert_into(drone_profile::table)
                    .values(NewDroneProfile {
                        id: &id,
                        make_key: &make_key,
                        model_key: &model_key,
                        firmware_key: &firmware_key,
                        make: &doc.drone.make,
                        model: &doc.drone.model,
                        firmware: doc.drone.firmware.as_deref(),
                        recipe_yaml: &yaml,
                        source: source_str,
                        created_at: now,
                        updated_at: now,
                    })
                    .on_conflict((
                        drone_profile::make_key,
                        drone_profile::model_key,
                        drone_profile::firmware_key,
                    ))
                    .do_update()
                    .set(DroneProfileChangeset {
                        make: &doc.drone.make,
                        model: &doc.drone.model,
                        firmware: doc.drone.firmware.as_deref(),
                        recipe_yaml: &yaml,
                        source: source_str,
                        updated_at: now,
                    })
                    .execute(db)?;
                let stored = drone_profile::table
                    .find(&id)
                    .select(StoredDroneProfile::as_select())
                    .first(db)?;
                Ok(stored.into_model())
            })
        })
        .map_err(DroneProfileError::from)
    }

    /// Fetches one stored drone profile by id.
    pub(crate) fn get_drone_profile(&self, id: &str) -> Result<Option<DroneProfile>, SessionError> {
        self.with_db(|db| {
            Ok(drone_profile::table
                .find(id)
                .select(StoredDroneProfile::as_select())
                .first(db)
                .optional()?
                .map(StoredDroneProfile::into_model))
        })
    }

    /// Deletes one drone profile; returns `true` when a row was removed.
    pub(crate) fn delete_drone_profile(&self, id: &str) -> Result<bool, SessionError> {
        self.with_db(|db| {
            let deleted = diesel::delete(drone_profile::table.find(id)).execute(db)?;
            Ok(deleted > 0)
        })
    }

    /// Every stored profile parsed for import. Best-effort: database errors or
    /// unparseable recipes are logged and skipped.
    pub(crate) fn load_prepared_drone_profiles(&self) -> Vec<PreparedProfile> {
        let profiles = match self.list_drone_profiles() {
            Ok(profiles) => profiles,
            Err(err) => {
                eprintln!("warning: drone profiles not applied to this import: {err}");
                return Vec::new();
            }
        };
        profiles
            .iter()
            .filter_map(|profile| match parse_recipe(&profile.recipe_yaml) {
                Ok(doc) => Some(prepare_profile(&profile.id, &doc)),
                Err(err) => {
                    eprintln!("warning: skipping drone profile '{}': {err}", profile.id);
                    None
                }
            })
            .collect()
    }

    /// Stores a contribution as `queued`.
    pub(crate) fn queue_drone_contribution(
        &self,
        contribution: &DroneContribution,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            diesel::insert_into(drone_contribution::table)
                .values(NewDroneContribution {
                    id: &contribution.id,
                    profile_id: &contribution.profile_id,
                    payload_yaml: &contribution.payload_yaml,
                    contributor_kind: contribution.contributor_kind.as_str(),
                    contributor_name: contribution.contributor_name.as_deref(),
                    status: &contribution.status,
                    created_at: &contribution.created_at,
                })
                .execute(db)?;
            Ok(())
        })
    }

    /// Lists queued contributions, newest first.
    pub(crate) fn list_drone_contributions(&self) -> Result<Vec<DroneContribution>, SessionError> {
        self.with_db(|db| {
            Ok(drone_contribution::table
                .order((
                    drone_contribution::created_at.desc(),
                    drone_contribution::id.asc(),
                ))
                .select(StoredDroneContribution::as_select())
                .load(db)?
                .into_iter()
                .map(StoredDroneContribution::into_model)
                .collect())
        })
    }

    /// Deletes one queued contribution; returns `true` when a row was removed.
    pub(crate) fn delete_drone_contribution(&self, id: &str) -> Result<bool, SessionError> {
        self.with_db(|db| {
            let deleted = diesel::delete(drone_contribution::table.find(id)).execute(db)?;
            Ok(deleted > 0)
        })
    }

    /// Updates an image's telemetry and GSD after applying a drone profile.
    pub(crate) fn update_image_geometry(
        &self,
        image_id: Uuid,
        metadata: &ImageMetadata,
    ) -> Result<(), SessionError> {
        let gsd = estimate_gsd(&GsdInput::from_metadata(metadata));
        self.with_db(|db| {
            diesel::update(image::table.find(image_id.to_string()))
                .set(ImageGeometryChangeset {
                    gps_altitude_m: metadata.gps_altitude_m,
                    heading_deg: camera_heading_deg(metadata),
                    relative_altitude_m: metadata.relative_altitude_m,
                    focal_length_mm: metadata.focal_length_mm.map(f64::from),
                    focal_length_35mm: metadata.focal_length_35mm.map(i64::from),
                    gsd_m: gsd.map(|g| g.gsd_m),
                    gsd_source: gsd.map_or(GSD_UNAVAILABLE, |g| g.source.as_str()),
                })
                .execute(db)?;
            Ok(())
        })
    }
}
