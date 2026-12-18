#![allow(dead_code)]

//! Pure tree-count comparison and summary (Module 10.5).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::modules::module_10::analysis::magnitude::ensure_same_locations;
use crate::modules::module_10::errors::TemporalChangeError;

/// Canonical unit string for tree crown counts (never `pp`).
pub const TREE_COUNT_UNIT: &str = "pohon";

/// Direction of a tree-count change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TreeCountDirection {
    /// More trees after than before.
    #[serde(rename = "bertambah")]
    Increased,
    /// Fewer trees after than before.
    #[serde(rename = "berkurang")]
    Decreased,
    /// The same number of trees.
    #[serde(rename = "tetap")]
    Unchanged,
}

impl TreeCountDirection {
    /// Stable label of the direction, as sent to the frontend.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Increased => "bertambah",
            Self::Decreased => "berkurang",
            Self::Unchanged => "tetap",
        }
    }
}

/// 10.5 Tree Count Change for one location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeCountChange {
    /// Location the counts belong to.
    pub location_id: String,
    /// Tree count before.
    pub before: u32,
    /// Tree count after.
    pub after: u32,
    /// `after - before`; negative when trees disappeared.
    pub change: i64,
    /// Whether the count went up, down or stayed the same.
    pub direction: TreeCountDirection,
    /// Unit of the counts.
    pub unit: String,
}

fn classify_tree_direction(change: i64) -> TreeCountDirection {
    match change {
        delta if delta > 0 => TreeCountDirection::Increased,
        delta if delta < 0 => TreeCountDirection::Decreased,
        _ => TreeCountDirection::Unchanged,
    }
}

fn build_tree_count_change(location_id: &str, before: u32, after: u32) -> TreeCountChange {
    let change = i64::from(after) - i64::from(before);
    TreeCountChange {
        location_id: location_id.to_string(),
        before,
        after,
        change,
        direction: classify_tree_direction(change),
        unit: TREE_COUNT_UNIT.to_string(),
    }
}

/// 10.5 Tree Count Change across matching locations. Zero (`0`) counts are valid. Pure.
pub fn calculate_tree_count_changes(
    before_counts: &BTreeMap<String, u32>,
    after_counts: &BTreeMap<String, u32>,
) -> Result<Vec<TreeCountChange>, TemporalChangeError> {
    ensure_same_locations(before_counts, after_counts)?;

    Ok(before_counts
        .iter()
        .filter_map(|(location_id, &before)| {
            after_counts
                .get(location_id)
                .map(|&after| build_tree_count_change(location_id, before, after))
        })
        .collect())
}

/// Aggregated tree-count delta statistics produced with `Iterator::fold`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeCountSummary {
    /// Number of locations compared.
    pub total_locations: usize,
    /// Total tree count before.
    pub total_before: u64,
    /// Total tree count after.
    pub total_after: u64,
    /// Total after minus total before.
    pub net_change: i64,
    /// Number of locations with more trees.
    pub increased_count: usize,
    /// Number of locations with fewer trees.
    pub decreased_count: usize,
    /// Number of locations with the same count.
    pub unchanged_count: usize,
}

/// Pure fold over per-location tree-count changes.
pub fn summarize_tree_count_changes(results: &[TreeCountChange]) -> TreeCountSummary {
    results.iter().fold(
        TreeCountSummary {
            total_locations: results.len(),
            ..TreeCountSummary::default()
        },
        |acc, entry| TreeCountSummary {
            total_locations: acc.total_locations,
            total_before: acc.total_before + u64::from(entry.before),
            total_after: acc.total_after + u64::from(entry.after),
            net_change: acc.net_change + entry.change,
            increased_count: acc.increased_count
                + usize::from(entry.direction == TreeCountDirection::Increased),
            decreased_count: acc.decreased_count
                + usize::from(entry.direction == TreeCountDirection::Decreased),
            unchanged_count: acc.unchanged_count
                + usize::from(entry.direction == TreeCountDirection::Unchanged),
        },
    )
}
