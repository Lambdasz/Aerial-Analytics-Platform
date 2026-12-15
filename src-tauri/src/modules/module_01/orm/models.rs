//! Typed Diesel `Insertable`, `AsChangeset`, `Queryable`, and `Selectable`
//! models for Module 1 tables.

use diesel::{AsChangeset, Insertable, Queryable, Selectable};

use super::schema::{
    blur_finalize_queue, blur_queue, drone_contribution, drone_profile, image, project,
    schema_migration, session,
};
use crate::models::drone_profile::{
    ContributorKind, DroneContribution, DroneProfile, DroneProfileSource,
};
use crate::models::Image;
use crate::modules::module_01::flight_session::naive_to_db;

#[derive(Insertable)]
#[diesel(table_name = project)]
pub(super) struct NewProject<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = project, treat_none_as_null = true)]
pub(super) struct ProjectChangeset<'a> {
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub updated_at: &'a str,
}

#[derive(Insertable)]
#[diesel(table_name = session)]
pub(super) struct NewSession<'a> {
    pub id: &'a str,
    pub project_id: &'a str,
    pub name: &'a str,
    pub date_start: Option<&'a str>,
    pub date_end: Option<&'a str>,
    pub status: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = session)]
pub(super) struct SessionNameChangeset<'a> {
    pub name: &'a str,
    pub updated_at: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = session)]
pub(super) struct SessionStatusChangeset<'a> {
    pub status: &'a str,
    pub updated_at: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = session, treat_none_as_null = true)]
pub(super) struct SessionDateRangeChangeset {
    pub date_start: Option<String>,
    pub date_end: Option<String>,
    pub updated_at: String,
}

#[derive(Insertable)]
#[diesel(table_name = image)]
pub(super) struct NewImage {
    pub id: String,
    pub session_id: String,
    pub file_path: String,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub captured_at: Option<String>,
    pub gps_altitude_m: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: Option<String>,
    pub make: Option<String>,
    pub camera_model: Option<String>,
    pub source_path: Option<String>,
    pub content_hash: Option<String>,
    pub file_size: Option<i64>,
    pub raw_sibling_id: Option<String>,
    pub analysis_ready: Option<i64>,
    pub blur_score: Option<f64>,
    pub is_blurry: Option<i64>,
    pub heading_deg: Option<f64>,
    pub exposure_status: Option<String>,
    pub focal_length_mm: Option<f64>,
    pub focal_length_35mm: Option<i64>,
    pub relative_altitude_m: Option<f64>,
    pub gsd_m: Option<f64>,
    pub gsd_source: Option<String>,
    pub heading_checked: Option<i64>,
}

impl NewImage {
    pub(super) fn from_model(image: &Image) -> Self {
        Self {
            id: image.id.to_string(),
            session_id: image.session_id.to_string(),
            file_path: image.file_path.clone(),
            location_lat: image.location_lat,
            location_lon: image.location_lon,
            captured_at: image.captured_at.map(naive_to_db),
            gps_altitude_m: image.gps_altitude_m,
            width: image.width.map(i64::from),
            height: image.height.map(i64::from),
            format: image.format.clone(),
            make: image.make.clone(),
            camera_model: image.camera_model.clone(),
            source_path: image.source_path.clone(),
            content_hash: image.content_hash.clone(),
            file_size: image.file_size.and_then(|size| i64::try_from(size).ok()),
            raw_sibling_id: image.raw_sibling_id.map(|id| id.to_string()),
            analysis_ready: image.analysis_ready.map(i64::from),
            blur_score: image.blur_score,
            is_blurry: image.is_blurry.map(i64::from),
            heading_deg: image.heading_deg,
            exposure_status: image.exposure_status.clone(),
            focal_length_mm: image.focal_length_mm,
            focal_length_35mm: image.focal_length_35mm.map(i64::from),
            relative_altitude_m: image.relative_altitude_m,
            gsd_m: image.gsd_m,
            gsd_source: image.gsd_source.clone(),
            heading_checked: Some(1),
        }
    }
}

#[derive(AsChangeset)]
#[diesel(table_name = image, treat_none_as_null = true)]
pub(super) struct ImageGsdChangeset<'a> {
    pub focal_length_mm: Option<f64>,
    pub focal_length_35mm: Option<i64>,
    pub relative_altitude_m: Option<f64>,
    pub gsd_m: Option<f64>,
    pub gsd_source: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = image, treat_none_as_null = true)]
pub(super) struct ImageGeometryChangeset<'a> {
    pub gps_altitude_m: Option<f64>,
    pub heading_deg: Option<f64>,
    pub relative_altitude_m: Option<f64>,
    pub focal_length_mm: Option<f64>,
    pub focal_length_35mm: Option<i64>,
    pub gsd_m: Option<f64>,
    pub gsd_source: &'a str,
}

#[derive(Insertable)]
#[diesel(table_name = blur_queue)]
pub(super) struct NewBlurQueueRow<'a> {
    pub image_id: &'a str,
    pub session_id: &'a str,
    pub queued_at: &'a str,
}

#[derive(Insertable)]
#[diesel(table_name = blur_finalize_queue)]
pub(super) struct NewBlurFinalizeRow<'a> {
    pub session_id: &'a str,
    pub queued_at: &'a str,
}

#[derive(Insertable)]
#[diesel(table_name = schema_migration)]
pub(super) struct NewSchemaMigration<'a> {
    pub name: &'a str,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = drone_profile)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct StoredDroneProfile {
    pub id: String,
    pub make: String,
    pub model: String,
    pub firmware: Option<String>,
    pub recipe_yaml: String,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

impl StoredDroneProfile {
    pub(super) fn into_model(self) -> DroneProfile {
        DroneProfile {
            id: self.id,
            make: self.make,
            model: self.model,
            firmware: self.firmware,
            recipe_yaml: self.recipe_yaml,
            source: DroneProfileSource::parse(&self.source),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Insertable)]
#[diesel(table_name = drone_profile)]
pub(super) struct NewDroneProfile<'a> {
    pub id: &'a str,
    pub make_key: &'a str,
    pub model_key: &'a str,
    pub firmware_key: &'a str,
    pub make: &'a str,
    pub model: &'a str,
    pub firmware: Option<&'a str>,
    pub recipe_yaml: &'a str,
    pub source: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = drone_profile, treat_none_as_null = true)]
pub(super) struct DroneProfileChangeset<'a> {
    pub make: &'a str,
    pub model: &'a str,
    pub firmware: Option<&'a str>,
    pub recipe_yaml: &'a str,
    pub source: &'a str,
    pub updated_at: &'a str,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = drone_contribution)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct StoredDroneContribution {
    pub id: String,
    pub profile_id: String,
    pub payload_yaml: String,
    pub contributor_kind: String,
    pub contributor_name: Option<String>,
    pub status: String,
    pub created_at: String,
}

impl StoredDroneContribution {
    pub(super) fn into_model(self) -> DroneContribution {
        DroneContribution {
            id: self.id,
            profile_id: self.profile_id,
            payload_yaml: self.payload_yaml,
            contributor_kind: ContributorKind::parse(&self.contributor_kind),
            contributor_name: self.contributor_name,
            status: self.status,
            created_at: self.created_at,
        }
    }
}

#[derive(Insertable)]
#[diesel(table_name = drone_contribution)]
pub(super) struct NewDroneContribution<'a> {
    pub id: &'a str,
    pub profile_id: &'a str,
    pub payload_yaml: &'a str,
    pub contributor_kind: &'a str,
    pub contributor_name: Option<&'a str>,
    pub status: &'a str,
    pub created_at: &'a str,
}
