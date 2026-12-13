//! Community contribution payloads (pure).
//!
//! A user may share a recipe that passed the checks. What is shared is
//! exactly the YAML built here and shown to the user first: the recipe,
//! the tag *names* the drone writes (never values), the check numbers, and
//! how the contributor wants to be credited. No photo, position, file path
//! or install id is ever part of it.

use serde::Serialize;

use crate::models::drone_profile::{ContributorKind, RecipeDocument, ValidationStats};

/// Schema of a contribution payload.
pub const CONTRIBUTION_SCHEMA: &str = "aap-drone-contribution/v1";
/// Longest contributor name, in characters.
pub const MAX_CONTRIBUTOR_NAME_CHARS: usize = 40;
/// Most tag names listed.
const MAX_TAG_NAMES: usize = 400;

/// Why a contribution could not be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContributionError {
    /// A name or pseudonym was chosen but nothing usable was typed.
    #[error("CONTRIBUTOR_NAME_REQUIRED: a name or pseudonym needs at least one letter or digit")]
    NameRequired,
}

/// Cleans a typed name: letters, digits, spaces, `.`, `-`, `'` only (so it
/// cannot mention a GitHub account, add Markdown or a link), whitespace
/// collapsed, at most [`MAX_CONTRIBUTOR_NAME_CHARS`] characters.
///
/// Pure, total. Returns `None` when nothing usable is left.
pub fn sanitize_contributor_name(raw: &str) -> Option<String> {
    let kept: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '\'') {
                c
            } else {
                ' '
            }
        })
        .collect();
    let joined = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = joined.chars().take(MAX_CONTRIBUTOR_NAME_CHARS).collect();
    let cut = cut.trim().to_string();
    cut.chars().any(char::is_alphanumeric).then_some(cut)
}

/// The credit line for a choice: `anonymous`, or the cleaned name.
///
/// # Errors
///
/// [`ContributionError::NameRequired`] when a name or pseudonym was chosen
/// but cleaning leaves nothing.
pub fn contributor_credit(
    kind: ContributorKind,
    name: Option<&str>,
) -> Result<Option<String>, ContributionError> {
    match kind {
        ContributorKind::Anonymous => Ok(None),
        ContributorKind::Name | ContributorKind::Pseudonym => name
            .and_then(sanitize_contributor_name)
            .map(Some)
            .ok_or(ContributionError::NameRequired),
    }
}

#[derive(Serialize)]
struct Validation {
    images: usize,
    heading_track_median_deg: Option<f64>,
    gsd_median_cm: Option<f64>,
    overlap_median: Option<f64>,
}

#[derive(Serialize)]
struct Payload<'a> {
    contribution: &'static str,
    app_version: &'static str,
    contributed_by: &'a str,
    contributor_kind: &'static str,
    recipe: &'a RecipeDocument,
    tag_names: Vec<&'a str>,
    validation: Validation,
}

/// Builds the payload YAML exactly as it will be sent.
///
/// `credit` comes from [`contributor_credit`]. Tag names are de-duplicated
/// and sorted. Pure, total.
pub fn build_contribution_yaml(
    recipe: &RecipeDocument,
    tag_names: &[String],
    stats: &ValidationStats,
    kind: ContributorKind,
    credit: Option<&str>,
) -> String {
    let mut names: Vec<&str> = tag_names.iter().map(String::as_str).collect();
    names.sort_unstable();
    names.dedup();
    names.truncate(MAX_TAG_NAMES);
    let round = |v: Option<f64>, places: i32| {
        let factor = 10f64.powi(places);
        v.map(|v| (v * factor).round() / factor)
    };
    serde_yaml::to_string(&Payload {
        contribution: CONTRIBUTION_SCHEMA,
        app_version: env!("CARGO_PKG_VERSION"),
        contributed_by: credit.unwrap_or("anonymous"),
        contributor_kind: kind.as_str(),
        recipe,
        tag_names: names,
        validation: Validation {
            images: stats.images,
            heading_track_median_deg: round(stats.heading_track_median_deg, 1),
            gsd_median_cm: round(stats.gsd_median_cm, 2),
            overlap_median: round(stats.overlap_median, 2),
        },
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_01::drone_recipe::parse_recipe;

    #[test]
    fn names_are_cleaned() {
        assert_eq!(
            sanitize_contributor_name("  Budi   Santoso "),
            Some("Budi Santoso".into())
        );
        assert_eq!(
            sanitize_contributor_name("@octocat [x](http://e.vil)"),
            Some("octocat x http e.vil".into())
        );
        assert_eq!(
            sanitize_contributor_name("Ñandú O'Neil-Ré"),
            Some("Ñandú O'Neil-Ré".into())
        );
        assert_eq!(sanitize_contributor_name("\u{0}\u{7}**__"), None);
        assert_eq!(sanitize_contributor_name("...---"), None);
        let long = sanitize_contributor_name(&"a".repeat(100)).unwrap();
        assert_eq!(long.chars().count(), MAX_CONTRIBUTOR_NAME_CHARS);
    }

    #[test]
    fn credit_follows_the_choice() {
        assert_eq!(
            contributor_credit(ContributorKind::Anonymous, Some("Budi")),
            Ok(None)
        );
        assert_eq!(
            contributor_credit(ContributorKind::Pseudonym, Some("drone_fan")),
            Ok(Some("drone fan".into()))
        );
        assert_eq!(
            contributor_credit(ContributorKind::Name, Some("  ")),
            Err(ContributionError::NameRequired)
        );
        assert_eq!(
            contributor_credit(ContributorKind::Name, None),
            Err(ContributionError::NameRequired)
        );
    }

    #[test]
    fn payload_holds_only_what_is_shown() {
        let recipe = parse_recipe(
            "schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - map: {from: 'XMP:Camera:Yaw', to: heading_deg}\n",
        )
        .unwrap();
        let stats = ValidationStats {
            images: 12,
            heading_track_median_deg: Some(4.26),
            gsd_median_cm: Some(2.256),
            overlap_median: Some(0.7349),
        };
        let yaml = build_contribution_yaml(
            &recipe,
            &[
                "XMP:Camera:Yaw".into(),
                "EXIF:Make".into(),
                "XMP:Camera:Yaw".into(),
            ],
            &stats,
            ContributorKind::Anonymous,
            None,
        );
        let doc: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(doc["contribution"].as_str(), Some(CONTRIBUTION_SCHEMA));
        assert_eq!(doc["contributed_by"].as_str(), Some("anonymous"));
        assert_eq!(doc["tag_names"].as_sequence().unwrap().len(), 2);
        assert_eq!(doc["validation"]["gsd_median_cm"].as_f64(), Some(2.26));
        assert_eq!(doc["recipe"]["drone"]["make"].as_str(), Some("A"));
        let back: RecipeDocument = serde_yaml::from_value(doc["recipe"].clone()).unwrap();
        assert_eq!(back, recipe);
    }
}
