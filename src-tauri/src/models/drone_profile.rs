//! Drone metadata profiles: the recipe language and the stored profile.
//!
//! A drone that writes its telemetry under tags Module 1 does not know
//! (anything that is not DJI's `drone-dji:` XMP or standard EXIF) loses
//! that telemetry on import. A *recipe* tells the importer how to read it:
//! a short list of steps from a closed set ([`RecipeStep`]) that copy a
//! raw tag into an [`crate::models::ImageMetadata`] field, convert units or
//! shift an angle. Recipes are data, never code, so a recipe written by an
//! external LLM or shared by another user can only do what these steps
//! allow.
//!
//! The YAML form (the contract users paste in and out of the app):
//!
//! ```yaml
//! schema: aap-drone-recipe/v1
//! drone:
//!   make: "Autel Robotics"
//!   model: "XT705"
//!   firmware: null            # optional: EXIF Software, null = any
//! recipe:
//!   - map: { from: "XMP:Camera:Yaw", to: heading_deg }
//!   - offset: { field: heading_deg, add: 90 }
//!   - scale: { field: relative_altitude_m, by: 0.3048 }
//!   - copy: { from: gimbal_yaw_degree, to: heading_deg, if_missing: true }
//!   - focal_35mm_from_sensor: { sensor_width_mm: 13.2 }
//! ```

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Every tag read from one image, keyed `EXIF:<TagName>` or
/// `XMP:<prefix>:<Name>`, with the value as text.
///
/// Built by `module_01::metadata_extractor::read_raw_tags`. It holds GPS
/// tags too: anything that leaves the app must redact them first.
pub type RawTags = BTreeMap<String, String>;

/// The only recipe schema this build understands.
pub const RECIPE_SCHEMA: &str = "aap-drone-recipe/v1";

/// Upper bound on the steps of one recipe.
pub const MAX_RECIPE_STEPS: usize = 64;

/// A whole recipe document: which drone it is for and what to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeDocument {
    /// Must equal [`RECIPE_SCHEMA`].
    pub schema: String,
    /// The drone (camera) the recipe applies to.
    pub drone: DroneIdentity,
    /// The steps, run in order.
    #[serde(with = "serde_yaml::with::singleton_map_recursive")]
    pub recipe: Vec<RecipeStep>,
}

/// Which images a recipe applies to, matched against EXIF `Make`, `Model`
/// and `Software` (case and repeated whitespace ignored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DroneIdentity {
    /// EXIF `Make`.
    pub make: String,
    /// EXIF `Model`.
    pub model: String,
    /// EXIF `Software`; `None` matches every firmware.
    #[serde(default)]
    pub firmware: Option<String>,
}

/// One recipe step. The set is closed on purpose: a recipe can never do
/// anything but these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RecipeStep {
    /// Reads a raw tag as a number into a field.
    Map {
        /// Raw tag key, e.g. `XMP:Camera:Yaw`.
        from: String,
        /// Field to write.
        to: RecipeField,
        /// Only write when the field is still empty.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        if_missing: bool,
    },
    /// Copies one field into another.
    Copy {
        /// Field to read.
        from: RecipeField,
        /// Field to write.
        to: RecipeField,
        /// Only write when the target is still empty.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        if_missing: bool,
    },
    /// Adds a constant (e.g. a heading reference that is 90° off).
    Offset {
        /// Field to change.
        field: RecipeField,
        /// Amount added.
        add: f64,
    },
    /// Multiplies by a constant (unit conversion, sign flip).
    Scale {
        /// Field to change.
        field: RecipeField,
        /// Factor.
        by: f64,
    },
    /// Fills a missing 35 mm-equivalent focal length from the real focal
    /// length and the sensor width: `focal_mm × 36 / sensor_width_mm`.
    #[serde(rename = "focal_35mm_from_sensor")]
    Focal35mmFromSensor {
        /// Sensor width in millimetres.
        sensor_width_mm: f64,
    },
}

/// The [`crate::models::ImageMetadata`] fields a recipe may write. Only
/// numeric geometry fields: identity, time and GPS position are not
/// recipe-editable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeField {
    /// Degrees clockwise from true north, normalised to `[0, 360)`.
    HeadingDeg,
    /// Metres above the take-off point.
    RelativeAltitudeM,
    /// Metres, barometric or ellipsoid (vendor-specific).
    AbsoluteAltitudeM,
    /// Metres above sea level.
    GpsAltitudeM,
    /// Degrees.
    GimbalRollDegree,
    /// Degrees, normalised to `[-180, 180)`.
    GimbalYawDegree,
    /// Degrees; -90 looks straight down.
    GimbalPitchDegree,
    /// Degrees.
    FlightRollDegree,
    /// Degrees, normalised to `[-180, 180)`.
    FlightYawDegree,
    /// Degrees.
    FlightPitchDegree,
    /// Real focal length in millimetres.
    FocalLengthMm,
    /// 35 mm-equivalent focal length in millimetres (rounded).
    #[serde(rename = "focal_length_35mm")]
    FocalLength35mm,
}

impl RecipeField {
    /// The field's name as written in a recipe.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HeadingDeg => "heading_deg",
            Self::RelativeAltitudeM => "relative_altitude_m",
            Self::AbsoluteAltitudeM => "absolute_altitude_m",
            Self::GpsAltitudeM => "gps_altitude_m",
            Self::GimbalRollDegree => "gimbal_roll_degree",
            Self::GimbalYawDegree => "gimbal_yaw_degree",
            Self::GimbalPitchDegree => "gimbal_pitch_degree",
            Self::FlightRollDegree => "flight_roll_degree",
            Self::FlightYawDegree => "flight_yaw_degree",
            Self::FlightPitchDegree => "flight_pitch_degree",
            Self::FocalLengthMm => "focal_length_mm",
            Self::FocalLength35mm => "focal_length_35mm",
        }
    }
}

/// Stable codes for a recipe that cannot be used. The same codes appear in
/// the UI, in YAML handed to an external LLM, and in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecipeErrorCode {
    /// The text is not YAML.
    InvalidYaml,
    /// YAML, but not the recipe shape (unknown step or field, wrong type).
    InvalidRecipe,
    /// `schema` is not [`RECIPE_SCHEMA`].
    UnsupportedSchema,
    /// `drone.make` or `drone.model` is blank or too long.
    MissingIdentity,
    /// `recipe` has no steps.
    EmptyRecipe,
    /// More than [`MAX_RECIPE_STEPS`] steps.
    TooManySteps,
    /// A number or tag name in a step is out of range.
    InvalidValue,
    /// A `copy` step reads and writes the same field.
    SameField,
}

impl RecipeErrorCode {
    /// The code as text, e.g. `INVALID_YAML`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidYaml => "INVALID_YAML",
            Self::InvalidRecipe => "INVALID_RECIPE",
            Self::UnsupportedSchema => "UNSUPPORTED_SCHEMA",
            Self::MissingIdentity => "MISSING_IDENTITY",
            Self::EmptyRecipe => "EMPTY_RECIPE",
            Self::TooManySteps => "TOO_MANY_STEPS",
            Self::InvalidValue => "INVALID_VALUE",
            Self::SameField => "SAME_FIELD",
        }
    }
}

/// Why a recipe was refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct RecipeError {
    /// Stable code.
    pub code: RecipeErrorCode,
    /// Human-readable detail (English; it is also read by LLMs).
    pub message: String,
    /// 1-based step number, when one step is at fault.
    pub step: Option<usize>,
}

/// Something a step could not do on one image. Not an error: the image
/// keeps the value it had, and the note says why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeNote {
    /// Stable code.
    pub code: RecipeNoteCode,
    /// 1-based step number.
    pub step: usize,
    /// The tag or field involved.
    pub detail: String,
}

/// Codes for [`RecipeNote`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecipeNoteCode {
    /// A `map` step's tag is not in the image.
    TagNotFound,
    /// A `map` step's tag is not a number.
    TagNotNumeric,
    /// A step reads a field that is empty.
    FieldEmpty,
    /// The result does not fit the field (e.g. a negative focal length).
    ValueOutOfRange,
}

/// Where a stored profile came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DroneProfileSource {
    /// Saved by this user (pasted or edited here).
    User,
    /// Downloaded from the community profile list.
    Community,
}

impl DroneProfileSource {
    /// Database value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Community => "community",
        }
    }

    /// Parses a database value; unknown values read as `User`.
    pub fn parse(value: &str) -> Self {
        match value {
            "community" => Self::Community,
            _ => Self::User,
        }
    }
}

/// A recipe stored in the `drone_profile` table, as sent over IPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DroneProfile {
    /// UUID.
    pub id: String,
    /// EXIF `Make` as written in the recipe.
    pub make: String,
    /// EXIF `Model` as written in the recipe.
    pub model: String,
    /// EXIF `Software`, `None` for every firmware.
    pub firmware: Option<String>,
    /// The recipe document in canonical YAML.
    pub recipe_yaml: String,
    /// Origin of the profile.
    pub source: DroneProfileSource,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339.
    pub updated_at: String,
}

/// Outcome of one automatic check of a recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    /// The check passed.
    Pass,
    /// Not enough data to check (no GPS track, too few images).
    Skipped,
    /// Suspicious; the user decides.
    Warn,
    /// The recipe is very likely wrong; it cannot be saved or shared.
    Fail,
}

/// Stable codes of the automatic checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckCode {
    /// The recipe's drone matches images of the session.
    MatchingImages,
    /// Heading, relative altitude and 35 mm focal length are filled.
    RequiredFields,
    /// Heading follows the GPS flight direction (or its reverse).
    HeadingVsTrack,
    /// Ground sample distance is plausible for a drone survey.
    GsdRange,
    /// Consecutive footprints overlap like a survey flight.
    FootprintOverlap,
    /// Every step could act on every image.
    StepNotes,
}

/// One check result. `value` is the measured number (degrees, cm/px or a
/// fraction 0–1); `count`/`total` count images.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeCheck {
    /// Which check.
    pub code: CheckCode,
    /// Result.
    pub status: CheckStatus,
    /// Measured value, if any.
    pub value: Option<f64>,
    /// Images that satisfied the check.
    pub count: usize,
    /// Images the check looked at.
    pub total: usize,
    /// English explanation (also written into LLM feedback).
    pub message: String,
}

/// How many images one step could not act on, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteCount {
    /// 1-based step.
    pub step: usize,
    /// Reason.
    pub code: RecipeNoteCode,
    /// Tag or field involved.
    pub detail: String,
    /// Images affected.
    pub images: usize,
}

/// One camera footprint before and after the recipe, in local metres
/// (east `x`, north `y`) around the first sampled image, for drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FootprintPair {
    /// Metres east of the first sample.
    pub x: f64,
    /// Metres north of the first sample.
    pub y: f64,
    /// Footprint before the recipe, if computable.
    pub before: Option<Footprint>,
    /// Footprint after the recipe, if computable.
    pub after: Option<Footprint>,
}

/// A ground footprint rectangle centred on the camera.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Footprint {
    /// Ground width (image x axis) in metres.
    pub width_m: f64,
    /// Ground height (image y axis) in metres.
    pub height_m: f64,
    /// Rotation, degrees clockwise from north (0 when unknown).
    pub heading_deg: f64,
}

/// Summary numbers that travel with a shared recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ValidationStats {
    /// Images the recipe was tried on.
    pub images: usize,
    /// Median heading difference to the flight direction, degrees.
    pub heading_track_median_deg: Option<f64>,
    /// Median GSD, cm/px.
    pub gsd_median_cm: Option<f64>,
    /// Median forward overlap, 0–1.
    pub overlap_median: Option<f64>,
}

/// Dry run of a recipe over a session's images.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipePreview {
    /// The recipe as it would be stored.
    pub recipe_yaml: String,
    /// Worst check status.
    pub status: CheckStatus,
    /// Session images of the recipe's drone.
    pub matched_images: usize,
    /// Images actually tried (evenly spread when there are many).
    pub sampled_images: usize,
    /// Check results.
    pub checks: Vec<RecipeCheck>,
    /// Steps that could not act, aggregated.
    pub notes: Vec<NoteCount>,
    /// Footprints for drawing.
    pub footprints: Vec<FootprintPair>,
    /// Numbers for a contribution.
    pub stats: ValidationStats,
}

/// One drone (camera) found in a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDrone {
    /// EXIF `Make`.
    pub make: String,
    /// EXIF `Model`.
    pub model: String,
    /// Images of this drone in the session.
    pub image_count: usize,
    /// Of those, images with no heading.
    pub missing_heading: usize,
    /// Of those, images with no relative altitude.
    pub missing_relative_altitude: usize,
    /// Of those, images with no GSD.
    pub missing_gsd: usize,
    /// Stored profile for this make/model (any firmware), if any.
    pub profile: Option<DroneProfile>,
}

/// Result of re-applying profiles to a session's stored images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApplyProfilesReport {
    /// Rows updated.
    pub updated: usize,
    /// Images with a profile whose file could not be read.
    pub unreadable: usize,
    /// Images with no matching profile (left as they were).
    pub unmatched: usize,
}

/// How a contributor wants to be credited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContributorKind {
    /// No name at all.
    Anonymous,
    /// Real name.
    Name,
    /// Pseudonym.
    Pseudonym,
}

impl ContributorKind {
    /// Database value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anonymous => "anonymous",
            Self::Name => "name",
            Self::Pseudonym => "pseudonym",
        }
    }

    /// Parses a database value; unknown values read as `Anonymous`.
    pub fn parse(value: &str) -> Self {
        match value {
            "name" => Self::Name,
            "pseudonym" => Self::Pseudonym,
            _ => Self::Anonymous,
        }
    }
}

/// A recipe queued for sharing with the community profile list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DroneContribution {
    /// UUID.
    pub id: String,
    /// Profile it was made from.
    pub profile_id: String,
    /// Exactly what will be sent (`aap-drone-contribution/v1` YAML).
    pub payload_yaml: String,
    /// Credit choice.
    pub contributor_kind: ContributorKind,
    /// Cleaned name, `None` when anonymous.
    pub contributor_name: Option<String>,
    /// `queued` until sent.
    pub status: String,
    /// RFC 3339.
    pub created_at: String,
}
