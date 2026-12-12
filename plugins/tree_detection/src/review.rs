//! Feature 7 - Detection Review: apply a reviewer's corrections.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::model::Detection;

const MANUAL_PREFIX: &str = "manual-";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewCorrections {
    pub remove_detection_ids: Vec<String>,
    pub manual_additions: Vec<Detection>,
    pub reviewer_id: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewOutput {
    pub final_detections: Vec<Detection>,
    /// Only ids that existed; unknown ids in the corrections are ignored.
    pub removed_ids: Vec<String>,
    pub added_count: usize,
    pub reviewer_id: String,
}

fn as_manual(detection: Detection) -> Detection {
    if detection.detection_id.starts_with(MANUAL_PREFIX) {
        return detection;
    }
    Detection {
        detection_id: format!("{MANUAL_PREFIX}{}", detection.detection_id),
        ..detection
    }
}

/// Remove false positives and add missed trees (ids prefixed `manual-`).
pub fn apply_review(detections: Vec<Detection>, corrections: ReviewCorrections) -> ReviewOutput {
    let to_remove: HashSet<&str> = corrections
        .remove_detection_ids
        .iter()
        .map(String::as_str)
        .collect();
    let (removed, kept): (Vec<Detection>, Vec<Detection>) = detections
        .into_iter()
        .partition(|d| to_remove.contains(d.detection_id.as_str()));
    let added: Vec<Detection> = corrections
        .manual_additions
        .into_iter()
        .map(as_manual)
        .collect();
    ReviewOutput {
        added_count: added.len(),
        final_detections: kept.into_iter().chain(added).collect(),
        removed_ids: removed.into_iter().map(|d| d.detection_id).collect(),
        reviewer_id: corrections.reviewer_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BBox;

    fn tree(id: &str) -> Detection {
        Detection {
            detection_id: id.into(),
            bbox: BBox {
                x_min: 0.0,
                y_min: 0.0,
                x_max: 10.0,
                y_max: 10.0,
            },
            confidence: 0.8,
        }
    }

    #[test]
    fn removes_and_adds_with_manual_prefix() {
        let corrections = ReviewCorrections {
            remove_detection_ids: vec!["a".into(), "does-not-exist".into()],
            manual_additions: vec![tree("x"), tree("manual-y")],
            reviewer_id: "reviewer".into(),
            note: None,
        };
        let result = apply_review(vec![tree("a"), tree("b")], corrections);
        let ids: Vec<_> = result
            .final_detections
            .iter()
            .map(|d| d.detection_id.as_str())
            .collect();
        assert_eq!(ids, ["b", "manual-x", "manual-y"]);
        assert_eq!(result.removed_ids, ["a"]);
        assert_eq!(result.added_count, 2);
    }
}
