#![allow(dead_code)]

//! Pure land-cover class transition analysis (Module 10.4).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::modules::module_10::analysis::magnitude::ensure_same_locations;
use crate::modules::module_10::errors::TemporalChangeError;

/// One land-cover class transition between two observation periods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LandCoverChange {
    /// Location the classes belong to.
    pub location_id: String,
    /// Land-cover class before.
    pub before: String,
    /// Land-cover class after.
    pub after: String,
    /// Whether the class changed.
    pub changed: bool,
}

/// 10.4 Land-Cover Change. Compares matching locations between both periods. Pure.
pub fn identify_land_cover_changes(
    before_classes: &BTreeMap<String, String>,
    after_classes: &BTreeMap<String, String>,
) -> Result<Vec<LandCoverChange>, TemporalChangeError> {
    ensure_same_locations(before_classes, after_classes)?;

    Ok(before_classes
        .iter()
        .filter_map(|(location_id, before)| {
            after_classes.get(location_id).map(|after| LandCoverChange {
                location_id: location_id.clone(),
                before: before.clone(),
                after: after.clone(),
                changed: before != after,
            })
        })
        .collect())
}

/// Returns only locations whose land-cover class changed. Pure.
pub fn changed_areas(results: &[LandCoverChange]) -> Vec<&LandCoverChange> {
    results.iter().filter(|change| change.changed).collect()
}

/// Aggregated land-cover transition statistics produced with `Iterator::fold`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LandCoverSummary {
    /// Number of locations compared.
    pub total_locations: usize,
    /// Number of locations whose class changed.
    pub changed_count: usize,
    /// Number of locations whose class stayed the same.
    pub unchanged_count: usize,
    /// Count of each `before -> after` class transition.
    pub transitions: BTreeMap<String, usize>,
}

/// Pure fold over land-cover comparisons to summarise class transitions.
pub fn summarize_land_cover_transitions(results: &[LandCoverChange]) -> LandCoverSummary {
    let transitions =
        results
            .iter()
            .filter(|entry| entry.changed)
            .fold(BTreeMap::new(), |mut acc, entry| {
                let key = format!(
                    "{}_to_{}",
                    entry.before.trim().replace(' ', "_"),
                    entry.after.trim().replace(' ', "_")
                );
                *acc.entry(key).or_insert(0) += 1;
                acc
            });
    let changed_count = results.iter().filter(|entry| entry.changed).count();
    LandCoverSummary {
        total_locations: results.len(),
        changed_count,
        unchanged_count: results.len().saturating_sub(changed_count),
        transitions,
    }
}
