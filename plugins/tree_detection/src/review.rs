//! Feature 7 - Detection Review: apply a reviewer's corrections.
// Ref: Zheng et al. (2023), arXiv:2310.13481 — human-in-the-loop crown verification & correction.

use std::collections::HashSet;

use crate::error::{PluginError, Result};
use crate::model::{BBox, Detection};

const MANUAL_PREFIX: &str = "manual-";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReviewCorrections {
    pub remove_detection_ids: Vec<String>,
    pub manual_additions: Vec<Detection>,
    pub reviewer_id: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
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

fn parse_manual_box(raw: &str, sequence: usize) -> Result<Detection> {
    let nums: Vec<f64> = raw
        .split(',')
        .map(|s| s.trim().parse::<f64>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| {
            PluginError::InvalidInput(format!(
                "review_add_boxes entry '{raw}' must be four numbers: x_min,y_min,x_max,y_max"
            ))
        })?;
    if nums.len() != 4 || nums[2] <= nums[0] || nums[3] <= nums[1] {
        return Err(PluginError::InvalidInput(format!(
            "review_add_boxes entry '{raw}' must satisfy x_max > x_min and y_max > y_min"
        )));
    }
    Ok(Detection {
        detection_id: format!("{MANUAL_PREFIX}{sequence:04}"),
        bbox: BBox {
            x_min: nums[0],
            y_min: nums[1],
            x_max: nums[2],
            y_max: nums[3],
        },
        confidence: 1.0,
    })
}

/// Parse Feature 7 UI parameters (`review_remove_ids`, `review_add_boxes`) into
/// [`ReviewCorrections`]. Returns `Ok(None)` when both inputs are blank. Pure.
pub fn parse_review_parameters(
    remove_ids_csv: &str,
    add_boxes_semicolon: &str,
) -> Result<Option<ReviewCorrections>> {
    let remove_detection_ids: Vec<String> = remove_ids_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let manual_additions: Vec<Detection> = add_boxes_semicolon
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
        .map(|(i, raw)| parse_manual_box(raw, i + 1))
        .collect::<Result<Vec<_>>>()?;
    if remove_detection_ids.is_empty() && manual_additions.is_empty() {
        return Ok(None);
    }
    Ok(Some(ReviewCorrections {
        remove_detection_ids,
        manual_additions,
        reviewer_id: "user".to_string(),
        note: None,
    }))
}

/// Remove false positives and add missed trees (ids prefixed `manual-`).
// Ref: Zheng et al. (2023), arXiv:2310.13481 — post-detection false-positive removal and manual crown addition.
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

    #[test]
    fn parses_review_parameters_from_ui_strings() {
        assert_eq!(parse_review_parameters("", "  ").unwrap(), None);
        let parsed = parse_review_parameters("id-1, id-2", "10,20,30,40; 50,60,80,90")
            .unwrap()
            .unwrap();
        assert_eq!(parsed.remove_detection_ids, ["id-1", "id-2"]);
        assert_eq!(parsed.manual_additions.len(), 2);
        assert_eq!(parsed.manual_additions[0].detection_id, "manual-0001");
        assert!(parse_review_parameters("", "bad,box").is_err());
    }
}
