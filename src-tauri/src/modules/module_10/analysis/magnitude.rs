#![allow(dead_code)]

//! Pure change magnitude classification, higher-order filters, and summary helpers (Module 10.6–10.7).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::modules::module_10::errors::TemporalChangeError;

/// Smallest magnitude classified as [`MagnitudeLevel::Medium`] (5%).
///
/// Below 5% falls within natural RGB illumination/classification noise for ExG
/// vegetation segmentation (Woebbecke et al., 1995; Meyer & Neto, 2008).
pub const MEDIUM_MAGNITUDE: f64 = 5.0;
/// Smallest magnitude classified as [`MagnitudeLevel::High`] (15%).
///
/// Reflects severe canopy disturbance or intensive regrowth in multi-temporal
/// land-cover change detection (Lu et al., 2004, IJRS 25(12):2365–2407).
pub const HIGH_MAGNITUDE: f64 = 15.0;
/// Default significance `threshold` of 10.7 (10%).
///
/// Aligned with the FAO Global Forest Resources Assessment (FAO FRA 2020)
/// 10% canopy cover criterion for meaningful vegetation cover change.
pub const DEFAULT_SIGNIFICANCE_THRESHOLD: f64 = 10.0;

/// Magnitude severity bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MagnitudeLevel {
    /// Small change.
    #[serde(rename = "rendah")]
    Low,
    /// Moderate change.
    #[serde(rename = "sedang")]
    Medium,
    /// Large change.
    #[serde(rename = "tinggi")]
    High,
}

/// Direction of a magnitude change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MagnitudeDirection {
    /// The value went up.
    #[serde(rename = "meningkat")]
    Increased,
    /// The value went down.
    #[serde(rename = "menurun")]
    Decreased,
    /// The value did not change.
    #[serde(rename = "tetap")]
    Unchanged,
}

impl MagnitudeDirection {
    /// Stable label of the direction, as sent to the frontend.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Increased => "meningkat",
            Self::Decreased => "menurun",
            Self::Unchanged => "tetap",
        }
    }
}

/// 10.6 Change Magnitude for one location.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeMagnitudeEntry {
    /// Location the values belong to.
    pub location_id: String,
    /// Value before.
    pub before: f64,
    /// Value after.
    pub after: f64,
    /// After minus before.
    pub change: f64,
    /// Absolute size of the change.
    pub magnitude: f64,
    /// Whether the value went up, down or stayed the same.
    pub direction: MagnitudeDirection,
    /// Magnitude class of the change.
    pub level: MagnitudeLevel,
}

/// Higher-order closure factory returning a reusable magnitude classifier. Pure.
pub fn make_magnitude_classifier(
    medium_threshold: f64,
    high_threshold: f64,
) -> Result<impl Fn(f64) -> Result<MagnitudeLevel, TemporalChangeError>, TemporalChangeError> {
    let medium = ensure_finite(medium_threshold)?;
    let high = ensure_finite(high_threshold)?;
    if medium < 0.0 || high < medium {
        return Err(TemporalChangeError::InvalidMagnitudeThresholds { medium, high });
    }
    Ok(move |magnitude: f64| {
        let val = ensure_finite(magnitude)?;
        if val < 0.0 {
            return Err(TemporalChangeError::NegativeMagnitude { value: val });
        }
        Ok(match val {
            v if v >= high => MagnitudeLevel::High,
            v if v >= medium => MagnitudeLevel::Medium,
            _ => MagnitudeLevel::Low,
        })
    })
}

/// 10.6 helper: classifies one magnitude using default thresholds. Pure.
pub fn classify_change_magnitude(magnitude: f64) -> Result<MagnitudeLevel, TemporalChangeError> {
    let classifier = make_magnitude_classifier(MEDIUM_MAGNITUDE, HIGH_MAGNITUDE)?;
    classifier(magnitude)
}

/// Aggregated magnitude distribution computed with `Iterator::fold`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MagnitudeSummary {
    /// Number of locations compared.
    pub total_locations: usize,
    /// Number of locations with a small change.
    pub low_count: usize,
    /// Number of locations with a moderate change.
    pub medium_count: usize,
    /// Number of locations with a large change.
    pub high_count: usize,
    /// Mean magnitude across locations.
    pub mean_magnitude: f64,
    /// Largest magnitude.
    pub max_magnitude: f64,
}

/// Pure fold over magnitude entries.
pub fn summarize_magnitudes(results: &[ChangeMagnitudeEntry]) -> MagnitudeSummary {
    if results.is_empty() {
        return MagnitudeSummary::default();
    }
    let (low, medium, high, sum, max_val) =
        results
            .iter()
            .fold((0usize, 0usize, 0usize, 0.0f64, 0.0f64), |acc, entry| {
                let (l, m, h, s, mx) = acc;
                let (nl, nm, nh) = match entry.level {
                    MagnitudeLevel::Low => (l + 1, m, h),
                    MagnitudeLevel::Medium => (l, m + 1, h),
                    MagnitudeLevel::High => (l, m, h + 1),
                };
                (nl, nm, nh, s + entry.magnitude, mx.max(entry.magnitude))
            });

    MagnitudeSummary {
        total_locations: results.len(),
        low_count: low,
        medium_count: medium,
        high_count: high,
        mean_magnitude: round_to_2(sum / results.len() as f64),
        max_magnitude: round_to_2(max_val),
    }
}

/// 10.6 Change Magnitude Analysis across matching locations. Pure.
pub fn calculate_change_magnitudes(
    before_values: &BTreeMap<String, f64>,
    after_values: &BTreeMap<String, f64>,
) -> Result<Vec<ChangeMagnitudeEntry>, TemporalChangeError> {
    ensure_same_locations(before_values, after_values)?;

    before_values
        .iter()
        .filter_map(|(location_id, before)| {
            after_values
                .get(location_id)
                .map(|after| (location_id, *before, *after))
        })
        .map(|(location_id, before, after)| {
            let before = ensure_observation_value(location_id, before)?;
            let after = ensure_observation_value(location_id, after)?;

            let raw_change = after - before;
            let raw_magnitude = raw_change.abs();

            Ok(ChangeMagnitudeEntry {
                location_id: location_id.clone(),
                before,
                after,
                change: round_to_2(raw_change),
                magnitude: round_to_2(raw_magnitude),
                direction: match raw_change {
                    change if change > 0.0 => MagnitudeDirection::Increased,
                    change if change < 0.0 => MagnitudeDirection::Decreased,
                    _ => MagnitudeDirection::Unchanged,
                },
                level: classify_change_magnitude(raw_magnitude)?,
            })
        })
        .collect()
}

/// 10.7 Change Area Detection result for one location.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignificantChangeArea {
    /// The change at this location.
    #[serde(flatten)]
    pub change: ChangeMagnitudeEntry,
    /// Whether the change passes the significance threshold.
    pub significant: bool,
}

/// 10.7 Change Area Detection against an inclusive magnitude threshold. Pure.
pub fn detect_significant_change_areas(
    before_values: &BTreeMap<String, f64>,
    after_values: &BTreeMap<String, f64>,
    threshold: f64,
) -> Result<Vec<SignificantChangeArea>, TemporalChangeError> {
    let threshold = ensure_finite(threshold)?;
    if threshold < 0.0 {
        return Err(TemporalChangeError::NegativeThreshold { value: threshold });
    }

    Ok(calculate_change_magnitudes(before_values, after_values)?
        .into_iter()
        .map(|change| SignificantChangeArea {
            significant: change.magnitude >= threshold,
            change,
        })
        .collect())
}

/// Generic higher-order filter over [`SignificantChangeArea`] slices. Pure.
pub fn filter_areas_by<P>(
    results: &[SignificantChangeArea],
    predicate: P,
) -> Vec<&SignificantChangeArea>
where
    P: Fn(&SignificantChangeArea) -> bool,
{
    results.iter().filter(|area| predicate(area)).collect()
}

/// 10.7 helper: only locations flagged as significant. Pure.
pub fn significant_areas(results: &[SignificantChangeArea]) -> Vec<&SignificantChangeArea> {
    filter_areas_by(results, |area| area.significant)
}

pub(crate) fn ensure_finite(value: f64) -> Result<f64, TemporalChangeError> {
    match value {
        v if !v.is_finite() => Err(TemporalChangeError::NonFiniteValue { value: v }),
        v => Ok(v),
    }
}

pub(crate) fn ensure_same_locations<T>(
    before: &BTreeMap<String, T>,
    after: &BTreeMap<String, T>,
) -> Result<(), TemporalChangeError> {
    let only_before: Vec<String> = before
        .keys()
        .filter(|location_id| !after.contains_key(*location_id))
        .cloned()
        .collect();
    let only_after: Vec<String> = after
        .keys()
        .filter(|location_id| !before.contains_key(*location_id))
        .cloned()
        .collect();

    if only_before.is_empty() && only_after.is_empty() {
        Ok(())
    } else {
        Err(TemporalChangeError::MismatchedLocations {
            only_before,
            only_after,
        })
    }
}

fn ensure_observation_value(location_id: &str, value: f64) -> Result<f64, TemporalChangeError> {
    let value = ensure_finite(value)?;
    if value < 0.0 {
        return Err(TemporalChangeError::NegativeObservationValue {
            location_id: location_id.to_string(),
            value,
        });
    }
    Ok(value)
}

pub(crate) fn round_to_2(value: f64) -> f64 {
    (value * 100.0).round_ties_even() / 100.0
}
