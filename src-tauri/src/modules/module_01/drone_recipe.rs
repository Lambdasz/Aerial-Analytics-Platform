//! Drone metadata recipes: parse, validate, select and apply (pure).
//!
//! The recipe language is defined in [`crate::models::drone_profile`].
//! This module is the functional core around it: everything here is pure
//! and total over its inputs, so the same code checks a pasted recipe,
//! applies a stored one during import, and runs in tests. Storage lives in
//! [`super::drone_profile_store`].
//!
//! A recipe runs *after* the built-in extraction: DJI telemetry and EXIF
//! values are already in [`ImageMetadata`], and a recipe only fills or
//! corrects fields. An image whose drone has no profile is untouched, so
//! existing imports behave exactly as before.

use crate::models::drone_profile::{
    RawTags, RecipeDocument, RecipeError, RecipeErrorCode, RecipeField, RecipeNote, RecipeNoteCode,
    RecipeStep, MAX_RECIPE_STEPS, RECIPE_SCHEMA,
};
use crate::models::ImageMetadata;

/// Raw tag holding the firmware a profile may be pinned to.
pub const FIRMWARE_TAG: &str = "EXIF:Software";

/// Longest accepted `make`/`model`/`firmware` text.
const MAX_IDENTITY_LEN: usize = 100;
/// Longest accepted raw tag key in a `map` step.
const MAX_TAG_KEY_LEN: usize = 200;
/// Largest accepted `offset` amount.
const MAX_OFFSET: f64 = 100_000.0;
/// Largest accepted `scale` factor magnitude.
const MAX_SCALE: f64 = 1_000_000.0;
/// Largest accepted sensor width in millimetres.
const MAX_SENSOR_WIDTH_MM: f64 = 100.0;
/// Largest 35 mm-equivalent focal length a field accepts.
const MAX_FOCAL_35MM: f64 = 2000.0;

/// A stored profile ready to apply: identity keys plus parsed steps.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedProfile {
    /// Profile id.
    pub id: String,
    /// [`identity_key`] of the make.
    pub make_key: String,
    /// [`identity_key`] of the model.
    pub model_key: String,
    /// [`identity_key`] of the firmware; empty matches every firmware.
    pub firmware_key: String,
    /// The steps.
    pub steps: Vec<RecipeStep>,
}

/// What applying a recipe to one image produced.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeOutcome {
    /// The metadata after every step.
    pub metadata: ImageMetadata,
    /// Steps that could not act on this image.
    pub notes: Vec<RecipeNote>,
}

/// Normalises a make/model/firmware for matching: trimmed, inner
/// whitespace collapsed, lower case.
///
/// Pure, total.
pub fn identity_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Removes a Markdown code fence around pasted text (` ```yaml … ``` `), as
/// LLM replies usually carry one.
///
/// Pure, total. Text without a fence is returned trimmed.
pub fn strip_code_fence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    // Drop the info string (`yaml`) up to the end of the opening line.
    let body = rest.split_once('\n').map_or("", |(_, body)| body);
    body.trim_end().strip_suffix("```").unwrap_or(body).trim()
}

/// Parses and validates a recipe document.
///
/// Accepts a Markdown-fenced reply. Blank `firmware` reads as `None` and
/// identity text is trimmed.
///
/// # Errors
///
/// [`RecipeErrorCode::InvalidYaml`] for text that is not YAML,
/// [`RecipeErrorCode::InvalidRecipe`] for YAML of the wrong shape, and any
/// error of [`validate_recipe`].
pub fn parse_recipe(text: &str) -> Result<RecipeDocument, RecipeError> {
    let body = strip_code_fence(text);
    let value: serde_yaml::Value =
        serde_yaml::from_str(body).map_err(|err| error(RecipeErrorCode::InvalidYaml, err, None))?;
    let mut doc: RecipeDocument = serde_yaml::from_value(value)
        .map_err(|err| error(RecipeErrorCode::InvalidRecipe, err, None))?;
    doc.drone.make = doc.drone.make.trim().to_string();
    doc.drone.model = doc.drone.model.trim().to_string();
    doc.drone.firmware = doc
        .drone
        .firmware
        .map(|firmware| firmware.trim().to_string())
        .filter(|firmware| !firmware.is_empty());
    for step in &mut doc.recipe {
        if let RecipeStep::Map { from, .. } = step {
            *from = from.trim().to_string();
        }
    }
    validate_recipe(&doc)?;
    Ok(doc)
}

/// Serialises a recipe document to canonical YAML (what is stored).
///
/// # Errors
///
/// [`RecipeErrorCode::InvalidRecipe`] if serialisation fails, which a
/// document produced by [`parse_recipe`] never does.
pub fn recipe_to_yaml(doc: &RecipeDocument) -> Result<String, RecipeError> {
    serde_yaml::to_string(doc).map_err(|err| error(RecipeErrorCode::InvalidRecipe, err, None))
}

/// Checks a recipe document beyond its shape.
///
/// # Errors
///
/// The first problem found, with the 1-based step number when one step is
/// at fault.
pub fn validate_recipe(doc: &RecipeDocument) -> Result<(), RecipeError> {
    if doc.schema.trim() != RECIPE_SCHEMA {
        return Err(error(
            RecipeErrorCode::UnsupportedSchema,
            format!("schema must be \"{RECIPE_SCHEMA}\", got \"{}\"", doc.schema),
            None,
        ));
    }
    let identity = [
        ("drone.make", Some(doc.drone.make.as_str())),
        ("drone.model", Some(doc.drone.model.as_str())),
        ("drone.firmware", doc.drone.firmware.as_deref()),
    ];
    for (name, value) in identity {
        let Some(value) = value else { continue };
        if value.trim().is_empty() || value.chars().count() > MAX_IDENTITY_LEN {
            return Err(error(
                RecipeErrorCode::MissingIdentity,
                format!("{name} must be 1 to {MAX_IDENTITY_LEN} characters"),
                None,
            ));
        }
    }
    if doc.recipe.is_empty() {
        return Err(error(
            RecipeErrorCode::EmptyRecipe,
            "recipe has no steps",
            None,
        ));
    }
    if doc.recipe.len() > MAX_RECIPE_STEPS {
        return Err(error(
            RecipeErrorCode::TooManySteps,
            format!(
                "recipe has {} steps; at most {MAX_RECIPE_STEPS} are allowed",
                doc.recipe.len()
            ),
            None,
        ));
    }
    for (index, step) in doc.recipe.iter().enumerate() {
        validate_step(step).map_err(|(code, message)| error(code, message, Some(index + 1)))?;
    }
    Ok(())
}

fn validate_step(step: &RecipeStep) -> Result<(), (RecipeErrorCode, String)> {
    let invalid = |message: String| Err((RecipeErrorCode::InvalidValue, message));
    match step {
        RecipeStep::Map { from, .. } => {
            if from.trim().is_empty() || from.chars().count() > MAX_TAG_KEY_LEN {
                return invalid(format!(
                    "map.from must be a tag key of 1 to {MAX_TAG_KEY_LEN} characters"
                ));
            }
        }
        RecipeStep::Copy { from, to, .. } => {
            if from == to {
                return Err((
                    RecipeErrorCode::SameField,
                    format!("copy reads and writes {}", from.as_str()),
                ));
            }
        }
        RecipeStep::Offset { add, .. } => {
            if !add.is_finite() || add.abs() > MAX_OFFSET {
                return invalid(format!("offset.add must be a number within ±{MAX_OFFSET}"));
            }
        }
        RecipeStep::Scale { by, .. } => {
            if !by.is_finite() || *by == 0.0 || by.abs() > MAX_SCALE {
                return invalid(format!(
                    "scale.by must be a non-zero number within ±{MAX_SCALE}"
                ));
            }
        }
        RecipeStep::Focal35mmFromSensor { sensor_width_mm } => {
            if !sensor_width_mm.is_finite()
                || *sensor_width_mm <= 0.0
                || *sensor_width_mm > MAX_SENSOR_WIDTH_MM
            {
                return invalid(format!(
                    "focal_35mm_from_sensor.sensor_width_mm must be above 0 and at most {MAX_SENSOR_WIDTH_MM}"
                ));
            }
        }
    }
    Ok(())
}

fn error(
    code: RecipeErrorCode,
    message: impl std::fmt::Display,
    step: Option<usize>,
) -> RecipeError {
    RecipeError {
        code,
        message: message.to_string(),
        step,
    }
}

/// Prepares a validated document for import-time use.
///
/// Pure, total.
pub fn prepare_profile(id: &str, doc: &RecipeDocument) -> PreparedProfile {
    PreparedProfile {
        id: id.to_string(),
        make_key: identity_key(&doc.drone.make),
        model_key: identity_key(&doc.drone.model),
        firmware_key: doc
            .drone
            .firmware
            .as_deref()
            .map(identity_key)
            .unwrap_or_default(),
        steps: doc.recipe.clone(),
    }
}

/// Picks the profile for an image: same make and model, preferring one
/// pinned to the image's firmware over one for every firmware.
///
/// Pure, total. `None` when the image has no make or model, or no profile
/// matches.
pub fn select_profile<'a>(
    profiles: &'a [PreparedProfile],
    make: Option<&str>,
    model: Option<&str>,
    firmware: Option<&str>,
) -> Option<&'a PreparedProfile> {
    let make = identity_key(make?);
    let model = identity_key(model?);
    let firmware = firmware.map(identity_key).unwrap_or_default();
    let same_drone =
        |profile: &&PreparedProfile| profile.make_key == make && profile.model_key == model;
    profiles
        .iter()
        .filter(same_drone)
        .find(|profile| !firmware.is_empty() && profile.firmware_key == firmware)
        .or_else(|| {
            profiles
                .iter()
                .filter(same_drone)
                .find(|profile| profile.firmware_key.is_empty())
        })
}

/// Applies the matching profile, if any, to one image's metadata.
///
/// Pure, total. Returns the metadata unchanged when no profile matches.
pub fn apply_matching_profile(
    profiles: &[PreparedProfile],
    tags: &RawTags,
    metadata: ImageMetadata,
) -> ImageMetadata {
    let firmware = tags.get(FIRMWARE_TAG).map(String::as_str);
    match select_profile(
        profiles,
        metadata.make.as_deref(),
        metadata.camera_model_name.as_deref(),
        firmware,
    ) {
        Some(profile) => apply_recipe(&profile.steps, tags, &metadata).metadata,
        None => metadata,
    }
}

/// Runs recipe steps over one image.
///
/// Pure, total: a step that cannot act leaves the field as it was and adds
/// a [`RecipeNote`]. After the last step, written angles are normalised
/// (heading to `[0, 360)`, yaw to `[-180, 180)`); fields no step wrote are
/// never touched.
pub fn apply_recipe(
    steps: &[RecipeStep],
    tags: &RawTags,
    metadata: &ImageMetadata,
) -> RecipeOutcome {
    let mut out = metadata.clone();
    let mut notes = Vec::new();
    let mut written: Vec<RecipeField> = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let number = index + 1;
        let note = |code, detail: &str| RecipeNote {
            code,
            step: number,
            detail: detail.to_string(),
        };
        let write = match step {
            RecipeStep::Map {
                from,
                to,
                if_missing,
            } => {
                if *if_missing && field_value(&out, *to).is_some() {
                    continue;
                }
                match lookup_tag(tags, from) {
                    None => Err(note(RecipeNoteCode::TagNotFound, from)),
                    Some(raw) => match parse_tag_number(raw) {
                        None => Err(note(RecipeNoteCode::TagNotNumeric, from)),
                        Some(value) => Ok((*to, value)),
                    },
                }
            }
            RecipeStep::Copy {
                from,
                to,
                if_missing,
            } => {
                if *if_missing && field_value(&out, *to).is_some() {
                    continue;
                }
                field_value(&out, *from)
                    .map(|value| (*to, value))
                    .ok_or_else(|| note(RecipeNoteCode::FieldEmpty, from.as_str()))
            }
            RecipeStep::Offset { field, add } => field_value(&out, *field)
                .map(|value| (*field, value + add))
                .ok_or_else(|| note(RecipeNoteCode::FieldEmpty, field.as_str())),
            RecipeStep::Scale { field, by } => field_value(&out, *field)
                .map(|value| (*field, value * by))
                .ok_or_else(|| note(RecipeNoteCode::FieldEmpty, field.as_str())),
            RecipeStep::Focal35mmFromSensor { sensor_width_mm } => {
                if out.focal_length_35mm.is_some() {
                    continue;
                }
                field_value(&out, RecipeField::FocalLengthMm)
                    .map(|focal| (RecipeField::FocalLength35mm, focal * 36.0 / sensor_width_mm))
                    .ok_or_else(|| {
                        note(
                            RecipeNoteCode::FieldEmpty,
                            RecipeField::FocalLengthMm.as_str(),
                        )
                    })
            }
        };
        match write {
            Ok((field, value)) => {
                if set_field(&mut out, field, value) {
                    if !written.contains(&field) {
                        written.push(field);
                    }
                } else {
                    notes.push(note(RecipeNoteCode::ValueOutOfRange, field.as_str()));
                }
            }
            Err(recipe_note) => notes.push(recipe_note),
        }
    }
    for field in written {
        normalise_angle(&mut out, field);
    }
    RecipeOutcome {
        metadata: out,
        notes,
    }
}

/// Finds a tag by exact key, then ignoring ASCII case (LLM-written recipes
/// often get the case of a tag name wrong).
fn lookup_tag<'a>(tags: &'a RawTags, key: &str) -> Option<&'a str> {
    tags.get(key)
        .or_else(|| {
            tags.iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
}

/// Reads a tag value as a number: a decimal (`+60.20`), a rational
/// (`43/10`), or a number followed by a unit (`4.3 mm`).
///
/// Pure, total. `None` for anything else or a non-finite result.
pub fn parse_tag_number(raw: &str) -> Option<f64> {
    let text = raw.trim();
    let text = text.strip_prefix('+').unwrap_or(text);
    let parse = |part: &str| part.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if let Some(value) = parse(text) {
        return Some(value);
    }
    if let Some((numerator, denominator)) = text.split_once('/') {
        let (numerator, denominator) = (parse(numerator)?, parse(denominator)?);
        return (denominator != 0.0)
            .then(|| numerator / denominator)
            .filter(|value| value.is_finite());
    }
    text.split_whitespace().next().and_then(parse)
}

fn field_value(metadata: &ImageMetadata, field: RecipeField) -> Option<f64> {
    match field {
        RecipeField::HeadingDeg => metadata.heading_deg,
        RecipeField::RelativeAltitudeM => metadata.relative_altitude_m,
        RecipeField::AbsoluteAltitudeM => metadata.absolute_altitude_m,
        RecipeField::GpsAltitudeM => metadata.gps_altitude_m,
        RecipeField::GimbalRollDegree => metadata.gimbal_roll_degree.map(f64::from),
        RecipeField::GimbalYawDegree => metadata.gimbal_yaw_degree.map(f64::from),
        RecipeField::GimbalPitchDegree => metadata.gimbal_pitch_degree.map(f64::from),
        RecipeField::FlightRollDegree => metadata.flight_roll_degree.map(f64::from),
        RecipeField::FlightYawDegree => metadata.flight_yaw_degree.map(f64::from),
        RecipeField::FlightPitchDegree => metadata.flight_pitch_degree.map(f64::from),
        RecipeField::FocalLengthMm => metadata.focal_length_mm.map(f64::from),
        RecipeField::FocalLength35mm => metadata.focal_length_35mm.map(f64::from),
    }
}

/// Writes a value; `false` (and nothing written) when it does not fit.
fn set_field(metadata: &mut ImageMetadata, field: RecipeField, value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    let as_f32 = value as f32;
    match field {
        RecipeField::HeadingDeg => metadata.heading_deg = Some(value),
        RecipeField::RelativeAltitudeM => metadata.relative_altitude_m = Some(value),
        RecipeField::AbsoluteAltitudeM => metadata.absolute_altitude_m = Some(value),
        RecipeField::GpsAltitudeM => metadata.gps_altitude_m = Some(value),
        RecipeField::GimbalRollDegree => metadata.gimbal_roll_degree = Some(as_f32),
        RecipeField::GimbalYawDegree => metadata.gimbal_yaw_degree = Some(as_f32),
        RecipeField::GimbalPitchDegree => metadata.gimbal_pitch_degree = Some(as_f32),
        RecipeField::FlightRollDegree => metadata.flight_roll_degree = Some(as_f32),
        RecipeField::FlightYawDegree => metadata.flight_yaw_degree = Some(as_f32),
        RecipeField::FlightPitchDegree => metadata.flight_pitch_degree = Some(as_f32),
        RecipeField::FocalLengthMm => {
            if value <= 0.0 {
                return false;
            }
            metadata.focal_length_mm = Some(as_f32);
        }
        RecipeField::FocalLength35mm => {
            let rounded = value.round();
            if !(1.0..=MAX_FOCAL_35MM).contains(&rounded) {
                return false;
            }
            metadata.focal_length_35mm = Some(rounded as u16);
        }
    }
    true
}

fn normalise_angle(metadata: &mut ImageMetadata, field: RecipeField) {
    let yaw = |value: f32| ((value + 180.0).rem_euclid(360.0)) - 180.0;
    match field {
        RecipeField::HeadingDeg => {
            metadata.heading_deg = metadata.heading_deg.map(|value| value.rem_euclid(360.0));
        }
        RecipeField::GimbalYawDegree => {
            metadata.gimbal_yaw_degree = metadata.gimbal_yaw_degree.map(yaw);
        }
        RecipeField::FlightYawDegree => {
            metadata.flight_yaw_degree = metadata.flight_yaw_degree.map(yaw);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
