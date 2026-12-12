//! YAML handed to an external LLM (pure).
//!
//! The app holds no LLM API key: the user copies a request, pastes it into
//! any LLM, and pastes the recipe it answers back. This module builds both
//! texts the user copies: the request ([`build_prompt_yaml`]) and, when a
//! recipe was refused or flagged, the feedback ([`build_feedback_yaml`]).
//! Both are serialised by `serde_yaml`, so tag values cannot break the
//! YAML, and keys and instructions are English: it is a machine contract.
//!
//! Privacy: values of position, serial-number and owner tags are replaced
//! by `<redacted>` ([`is_sensitive_tag`]); the key stays, so the LLM still
//! knows the tag exists.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::models::drone_profile::{
    DroneIdentity, RawTags, RecipeDocument, RecipeField, RecipeStep, RECIPE_SCHEMA,
};
use crate::models::ImageMetadata;

/// Schema of the request document.
pub const REQUEST_SCHEMA: &str = "aap-drone-recipe-request/v1";
/// Schema of the feedback document.
pub const FEEDBACK_SCHEMA: &str = "aap-drone-recipe-feedback/v1";
/// Placeholder for a hidden value.
pub const REDACTED: &str = "<redacted>";

/// Most tags listed in one request.
const MAX_PROMPT_TAGS: usize = 400;
/// Longest value listed, in characters.
const MAX_PROMPT_VALUE_CHARS: usize = 80;

const INSTRUCTIONS: &str = "An aerial imagery app cannot read the telemetry of this drone. \
Using only the tags listed under `tags` (values from a few sample images), write a recipe that \
fills the fields under `targets`, above all those under `missing`. Use only the operations in \
`allowed_ops`, and keep `schema` and `drone` exactly as in `recipe_template`. heading_deg is \
degrees clockwise from true north; gimbal_pitch_degree -90 looks straight down; \
relative_altitude_m is height above the take-off point, not above sea level. If no tag holds a \
value, leave that target out instead of guessing. Values shown as <redacted> were hidden for \
privacy. Reply with the recipe YAML only, without explanation.";

const FEEDBACK_INSTRUCTIONS: &str = "The app refused or flagged the recipe below. Fix the \
problems listed under `problems` and reply with the complete corrected recipe YAML only, \
without explanation. Keep `schema` and `drone` unchanged.";

/// Whether a tag's value must not leave the app: position, serial numbers,
/// owner and author fields.
///
/// Pure, total.
pub fn is_sensitive_tag(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let name = lower.rsplit(':').next().unwrap_or(&lower);
    const WORDS: &[&str] = &[
        "gps",
        "latitude",
        "longitude",
        "longtitude",
        "serial",
        "owner",
        "artist",
        "author",
        "creator",
        "copyright",
        "uniqueid",
        "location",
    ];
    WORDS.iter().any(|word| name.contains(word))
        || ["lat", "lon", "lng"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

#[derive(Serialize)]
struct TargetInfo {
    field: &'static str,
    unit: &'static str,
    meaning: &'static str,
    required: bool,
    /// Sample images that already have a value (built-in extraction).
    present_in: String,
}

#[derive(Serialize)]
struct OpInfo {
    op: &'static str,
    syntax: &'static str,
    meaning: &'static str,
}

#[derive(Serialize)]
struct RequestDoc<'a> {
    request: &'static str,
    instructions: &'static str,
    drone: &'a DroneIdentity,
    targets: Vec<TargetInfo>,
    missing: Vec<&'static str>,
    tags: BTreeMap<String, Vec<String>>,
    allowed_ops: Vec<OpInfo>,
    recipe_template: RecipeDocument,
}

/// (field, unit, meaning, required) for every recipe target.
const TARGETS: &[(RecipeField, &str, &str, bool)] = &[
    (
        RecipeField::HeadingDeg,
        "deg",
        "camera heading, clockwise from true north",
        true,
    ),
    (
        RecipeField::RelativeAltitudeM,
        "m",
        "height above the take-off point",
        true,
    ),
    (
        RecipeField::FocalLength35mm,
        "mm",
        "35 mm-equivalent focal length",
        true,
    ),
    (RecipeField::FocalLengthMm, "mm", "real focal length", false),
    (
        RecipeField::GimbalPitchDegree,
        "deg",
        "camera pitch; -90 looks straight down",
        false,
    ),
    (RecipeField::GimbalYawDegree, "deg", "gimbal yaw", false),
    (RecipeField::GimbalRollDegree, "deg", "gimbal roll", false),
    (RecipeField::FlightYawDegree, "deg", "aircraft yaw", false),
    (
        RecipeField::FlightPitchDegree,
        "deg",
        "aircraft pitch",
        false,
    ),
    (RecipeField::FlightRollDegree, "deg", "aircraft roll", false),
    (
        RecipeField::AbsoluteAltitudeM,
        "m",
        "barometric or ellipsoid altitude",
        false,
    ),
    (
        RecipeField::GpsAltitudeM,
        "m",
        "altitude above sea level",
        false,
    ),
];

const OPS: &[(&str, &str, &str)] = &[
    (
        "map",
        "{ from: <tag key from tags>, to: <target field>, if_missing: <true|false, optional> }",
        "read a tag as a number (decimal, rational like 43/10, or number with unit) into a field",
    ),
    (
        "copy",
        "{ from: <target field>, to: <target field>, if_missing: <true|false, optional> }",
        "copy one field into another",
    ),
    (
        "offset",
        "{ field: <target field>, add: <number> }",
        "add a constant, e.g. a heading whose zero is east (add: 90)",
    ),
    (
        "scale",
        "{ field: <target field>, by: <number> }",
        "multiply by a constant, e.g. feet to metres (by: 0.3048) or a sign flip (by: -1)",
    ),
    (
        "focal_35mm_from_sensor",
        "{ sensor_width_mm: <number> }",
        "fill a missing focal_length_35mm from focal_length_mm and the sensor width",
    ),
];

/// The request a user pastes into an external LLM.
///
/// `samples` are a few images of the drone after built-in extraction, with
/// their raw tags. Pure, total.
pub fn build_prompt_yaml(identity: &DroneIdentity, samples: &[(RawTags, ImageMetadata)]) -> String {
    let targets: Vec<TargetInfo> = TARGETS
        .iter()
        .map(|(field, unit, meaning, required)| TargetInfo {
            field: field.as_str(),
            unit,
            meaning,
            required: *required,
            present_in: format!(
                "{}/{}",
                samples
                    .iter()
                    .filter(|(_, metadata)| has_field(metadata, *field))
                    .count(),
                samples.len()
            ),
        })
        .collect();
    let missing = TARGETS
        .iter()
        .filter(|(field, ..)| {
            !samples
                .iter()
                .any(|(_, metadata)| has_field(metadata, *field))
        })
        .map(|(field, ..)| field.as_str())
        .collect();
    let doc = RequestDoc {
        request: REQUEST_SCHEMA,
        instructions: INSTRUCTIONS,
        drone: identity,
        targets,
        missing,
        tags: sample_tags(samples),
        allowed_ops: OPS
            .iter()
            .map(|(op, syntax, meaning)| OpInfo {
                op,
                syntax,
                meaning,
            })
            .collect(),
        recipe_template: RecipeDocument {
            schema: RECIPE_SCHEMA.to_string(),
            drone: identity.clone(),
            recipe: vec![RecipeStep::Map {
                from: "<tag key>".to_string(),
                to: RecipeField::HeadingDeg,
                if_missing: false,
            }],
        },
    };
    serde_yaml::to_string(&doc).unwrap_or_default()
}

/// Up to three values per tag (one when they agree), sensitive values
/// redacted, long values cut.
fn sample_tags(samples: &[(RawTags, ImageMetadata)]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (tags, _) in samples.iter().take(3) {
        for (key, value) in tags {
            if !out.contains_key(key) && out.len() >= MAX_PROMPT_TAGS {
                continue;
            }
            let shown = if is_sensitive_tag(key) {
                REDACTED.to_string()
            } else {
                value.chars().take(MAX_PROMPT_VALUE_CHARS).collect()
            };
            let values = out.entry(key.clone()).or_default();
            if !values.contains(&shown) {
                values.push(shown);
            }
        }
    }
    out
}

fn has_field(metadata: &ImageMetadata, field: RecipeField) -> bool {
    match field {
        RecipeField::HeadingDeg => metadata.heading_deg.is_some(),
        RecipeField::RelativeAltitudeM => metadata.relative_altitude_m.is_some(),
        RecipeField::AbsoluteAltitudeM => metadata.absolute_altitude_m.is_some(),
        RecipeField::GpsAltitudeM => metadata.gps_altitude_m.is_some(),
        RecipeField::GimbalRollDegree => metadata.gimbal_roll_degree.is_some(),
        RecipeField::GimbalYawDegree => metadata.gimbal_yaw_degree.is_some(),
        RecipeField::GimbalPitchDegree => metadata.gimbal_pitch_degree.is_some(),
        RecipeField::FlightRollDegree => metadata.flight_roll_degree.is_some(),
        RecipeField::FlightYawDegree => metadata.flight_yaw_degree.is_some(),
        RecipeField::FlightPitchDegree => metadata.flight_pitch_degree.is_some(),
        RecipeField::FocalLengthMm => metadata.focal_length_mm.is_some(),
        RecipeField::FocalLength35mm => metadata.focal_length_35mm.is_some(),
    }
}

/// One problem reported back to the LLM.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct FeedbackProblem {
    /// Stable code (`INVALID_RECIPE`, `HEADING_VS_TRACK`, …).
    pub code: String,
    /// English explanation.
    pub message: String,
}

#[derive(Serialize)]
struct FeedbackDoc<'a> {
    request: &'static str,
    instructions: &'static str,
    problems: &'a [FeedbackProblem],
    previous_recipe: &'a str,
}

/// The follow-up a user pastes into the LLM after a refused or flagged
/// recipe. Pure, total.
pub fn build_feedback_yaml(problems: &[FeedbackProblem], previous_recipe: &str) -> String {
    serde_yaml::to_string(&FeedbackDoc {
        request: FEEDBACK_SCHEMA,
        instructions: FEEDBACK_INSTRUCTIONS,
        problems,
        previous_recipe: previous_recipe.trim(),
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> DroneIdentity {
        DroneIdentity {
            make: "Autel Robotics".into(),
            model: "XT705".into(),
            firmware: None,
        }
    }

    fn sample(yaw: &str, lat: &str) -> (RawTags, ImageMetadata) {
        let tags: RawTags = [
            ("XMP:Camera:Yaw", yaw),
            ("XMP:drone-dji:GpsLatitude", lat),
            ("EXIF:GPSLatitude", lat),
            ("EXIF:BodySerialNumber", "SN-123"),
            ("XMP:Camera:RelativeAlt", "60.1"),
            ("EXIF:Note", "a: \"quoted\"\nnew line"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let metadata = ImageMetadata {
            focal_length_mm: Some(4.4),
            ..ImageMetadata::default()
        };
        (tags, metadata)
    }

    #[test]
    fn sensitive_tags_are_recognised() {
        for key in [
            "EXIF:GPSLatitude",
            "XMP:drone-dji:GpsLongtitude",
            "XMP:Camera:Lat",
            "XMP:Camera:RtkLon",
            "EXIF:BodySerialNumber",
            "EXIF:Artist",
            "EXIF:ImageUniqueID",
        ] {
            assert!(is_sensitive_tag(key), "{key}");
        }
        for key in [
            "XMP:Camera:RelativeAltitude",
            "EXIF:FocalLength",
            "XMP:Camera:Yaw",
        ] {
            assert!(!is_sensitive_tag(key), "{key}");
        }
    }

    #[test]
    fn request_redacts_and_lists_samples() {
        let yaml = build_prompt_yaml(
            &identity(),
            &[
                sample("12.5", "-6.2"),
                sample("12.5", "-6.3"),
                sample("190", "-6.4"),
            ],
        );
        assert!(!yaml.contains("-6.2") && !yaml.contains("SN-123"), "{yaml}");
        let doc: serde_yaml::Value = serde_yaml::from_str(&yaml).expect("valid yaml");
        assert_eq!(doc["request"].as_str(), Some(REQUEST_SCHEMA));
        let yaw = doc["tags"]["XMP:Camera:Yaw"].as_sequence().unwrap();
        assert_eq!(yaw.len(), 2, "identical values collapse");
        assert_eq!(doc["tags"]["EXIF:GPSLatitude"][0].as_str(), Some(REDACTED));
        let missing: Vec<_> = doc["missing"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(missing.contains(&"heading_deg"));
        assert!(!missing.contains(&"focal_length_mm"));
        // The template is itself a recipe once its placeholder is filled.
        let template = serde_yaml::to_string(&doc["recipe_template"]).unwrap();
        let filled = template.replace("<tag key>", "XMP:Camera:Yaw");
        crate::modules::module_01::drone_recipe::parse_recipe(&filled).expect("template parses");
    }

    #[test]
    fn feedback_round_trips() {
        let problems = vec![FeedbackProblem {
            code: "INVALID_RECIPE".into(),
            message: "step 2: unknown variant `rotate`".into(),
        }];
        let yaml = build_feedback_yaml(&problems, "schema: x\nrecipe: []\n");
        let doc: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(doc["problems"][0]["code"].as_str(), Some("INVALID_RECIPE"));
        assert_eq!(
            doc["previous_recipe"].as_str(),
            Some("schema: x\nrecipe: []")
        );
    }
}
