//! Feature 1 - Tree Detection.
//!
//! [`detect_trees`] is pure: the model runs behind the `predict` function the
//! caller passes in (the Python bridge in production, a fake in tests).
//! Candidate canopy plausibility checks are executed in parallel via Rayon over
//! immutable image borrows (deterministic order, zero shared mutable state).
//!
//! REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
//! learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
//! <https://doi.org/10.1111/2041-210X.13472> (`docs/references/weinstein_2020_deepforest_python_package.pdf`)
//! REFERENCE: Solovyev et al. (2021), Weighted boxes fusion: Ensembling boxes from
//! different object detection models (multi-view TTA box merging & IoU suppression),
//! Image and Vision Computing 107:104117, <https://doi.org/10.1016/j.imavis.2021.104117>
//! (docs/references/solovyev_2021_weighted_boxes_fusion.pdf)
//! REFERENCE: Zheng et al. (2021), Enhancing Geometric Factors in Model Learning and
//! Inference for Object Detection and Instance Segmentation (IoU & NMS), IEEE Trans.
//! Cybernetics, arXiv:2005.03572 (docs/references/zheng_2021_iou_nms_geometric_object_detection.pdf)

use image::RgbImage;
use rayon::prelude::*;

use crate::canopy::is_plausible_canopy;
use crate::error::Result;
use crate::imaging::{enhance_contrast, scaled_size};
use crate::model::{BBox, Detection, Detector, ScoredBox};
use crate::views::{plan_views, pyramid_scales, to_photo, RawRow, View};

/// Smallest crown diameter worth counting.
const MIN_CROWN_DIAMETER_M: f64 = 1.6;
const MIN_CROWN_PX_FLOOR: u32 = 24;
/// A box this much inside a larger one is a fragment of that crown.
const CONTAINMENT_THRESHOLD: f64 = 0.60;

/// Detector choice plus the parameters detection depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectorSettings {
    pub detector: Detector,
    pub iou_threshold: f64,
    pub gsd_cm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetectionOutput {
    pub detections: Vec<Detection>,
    pub model_name: &'static str,
}

pub fn detection_id(image_id: &str, model_name: &str, sequence: usize) -> String {
    format!("{image_id}-{model_name}-{sequence:04}")
}

fn intersection(a: &BBox, b: &BBox) -> f64 {
    let w = (a.x_max.min(b.x_max) - a.x_min.max(b.x_min)).max(0.0);
    let h = (a.y_max.min(b.y_max) - a.y_min.max(b.y_min)).max(0.0);
    w * h
}

/// Intersection over union (0 when the boxes do not overlap).
pub fn iou(a: &BBox, b: &BBox) -> f64 {
    let inter = intersection(a, b);
    let union = a.area_px() + b.area_px() - inter;
    if union > 0.0 {
        inter / union
    } else {
        0.0
    }
}

/// Share of `inner`'s area covered by `outer`.
fn inside_fraction(inner: &BBox, outer: &BBox) -> f64 {
    if inner.area_px() > 0.0 {
        intersection(inner, outer) / inner.area_px()
    } else {
        0.0
    }
}

fn sorted_by(mut boxes: Vec<ScoredBox>, key: fn(&ScoredBox) -> f64) -> Vec<ScoredBox> {
    boxes.sort_by(|a, b| key(b).total_cmp(&key(a)));
    boxes
}

/// `candidate` is a branch or sub-box of the whole crown `outer`, and `outer`
/// is confident enough to stand for it.
fn absorbed_by(candidate: &ScoredBox, outer: &ScoredBox) -> bool {
    let area_ratio = if outer.bbox.area_px() > 0.0 {
        candidate.bbox.area_px() / outer.bbox.area_px()
    } else {
        1.0
    };
    let inside = inside_fraction(&candidate.bbox, &outer.bbox);
    let nested = (area_ratio < 0.70 && inside >= CONTAINMENT_THRESHOLD)
        || (area_ratio < 0.25 && inside >= 0.45);
    nested && (outer.confidence >= 0.18 || outer.confidence >= 0.65 * candidate.confidence)
}

/// Fold step 1, largest boxes first: a fragment merges into its crown, which
/// takes the fragment's confidence when that is higher.
fn keep_outer_crown(mut kept: Vec<ScoredBox>, candidate: ScoredBox) -> Vec<ScoredBox> {
    match kept.iter().position(|outer| absorbed_by(&candidate, outer)) {
        Some(index) => kept[index].confidence = kept[index].confidence.max(candidate.confidence),
        None => kept.push(candidate),
    }
    kept
}

/// Fold step 2, most confident first: an overlapping box is a duplicate,
/// unless it is a clearly larger whole crown of similar confidence, which
/// then replaces the kept one.
fn keep_by_iou(iou_threshold: f64) -> impl Fn(Vec<ScoredBox>, ScoredBox) -> Vec<ScoredBox> {
    move |mut kept, candidate| {
        match kept
            .iter()
            .position(|other| iou(&candidate.bbox, &other.bbox) > iou_threshold)
        {
            Some(index) => {
                let other = kept[index];
                if candidate.bbox.area_px() > other.bbox.area_px() * 1.25
                    && candidate.confidence >= 0.80 * other.confidence
                {
                    kept[index] = ScoredBox {
                        bbox: candidate.bbox,
                        confidence: candidate.confidence.max(other.confidence),
                    };
                }
            }
            None => kept.push(candidate),
        }
        kept
    }
}

/// Merge crown fragments, then drop overlapping duplicates. Most confident first.
pub fn deduplicate(boxes: Vec<ScoredBox>, iou_threshold: f64) -> Vec<ScoredBox> {
    let crowns = sorted_by(boxes, |b| b.bbox.area_px())
        .into_iter()
        .fold(Vec::new(), keep_outer_crown);
    let unique = sorted_by(crowns, |b| b.confidence)
        .into_iter()
        .fold(Vec::new(), keep_by_iou(iou_threshold));
    sorted_by(unique, |b| b.confidence)
}

pub fn to_detections(boxes: Vec<ScoredBox>, image_id: &str, model_name: &str) -> Vec<Detection> {
    boxes
        .into_iter()
        .enumerate()
        .map(|(index, b)| Detection {
            detection_id: detection_id(image_id, model_name, index + 1),
            bbox: b.bbox,
            confidence: b.confidence,
        })
        .collect()
}

pub fn min_crown_px(gsd_cm: f64) -> u32 {
    ((MIN_CROWN_DIAMETER_M * 100.0 / gsd_cm).round() as u32).max(MIN_CROWN_PX_FLOOR)
}

/// Candidate crowns from DeepForest: multi-scale, flip-augmented views of the
/// contrast-enhanced photo, mapped back to photo pixels and kept only where
/// the original pixels look like canopy (checked in parallel via Rayon).
fn deepforest_candidates(
    photo: &RgbImage,
    gsd_cm: f64,
    predict: impl FnOnce(&RgbImage, &[View]) -> Result<Vec<Vec<RawRow>>>,
) -> Result<Vec<ScoredBox>> {
    let views = plan_views(&pyramid_scales(gsd_cm));
    let rows = predict(&enhance_contrast(photo), &views)?;
    let min_crown = min_crown_px(gsd_cm);
    let projected: Vec<ScoredBox> = views
        .iter()
        .zip(rows)
        .flat_map(|(view, rows)| {
            let size = scaled_size(photo.dimensions(), view.scale);
            rows.into_iter()
                .filter_map(move |row| to_photo(row, view, size))
        })
        .collect();
    Ok(projected
        .into_par_iter()
        .filter(|candidate| is_plausible_canopy(photo, candidate, min_crown))
        .collect())
}

/// Detect tree crowns in one RGB photo. `predict` runs the model on the
/// enhanced photo for every planned view and returns the raw boxes per view,
/// in plan order.
pub fn detect_trees(
    photo: &RgbImage,
    image_id: &str,
    settings: DetectorSettings,
    predict: impl FnOnce(&RgbImage, &[View]) -> Result<Vec<Vec<RawRow>>>,
) -> Result<DetectionOutput> {
    let candidates = match settings.detector {
        Detector::DeepForest => deepforest_candidates(photo, settings.gsd_cm, predict)?,
        Detector::Stub => Vec::new(),
    };
    let model_name = settings.detector.name();
    Ok(DetectionOutput {
        detections: to_detections(
            deduplicate(candidates, settings.iou_threshold),
            image_id,
            model_name,
        ),
        model_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn scored(x_min: f64, y_min: f64, x_max: f64, y_max: f64, confidence: f64) -> ScoredBox {
        ScoredBox {
            bbox: BBox {
                x_min,
                y_min,
                x_max,
                y_max,
            },
            confidence,
        }
    }

    fn confidences(boxes: &[ScoredBox]) -> Vec<f64> {
        boxes.iter().map(|b| b.confidence).collect()
    }

    #[test]
    fn overlapping_boxes_keep_the_most_confident() {
        let boxes = vec![
            scored(0.0, 0.0, 10.0, 10.0, 0.6),
            scored(1.0, 1.0, 11.0, 11.0, 0.9),
            scored(2.0, 2.0, 5.0, 5.0, 0.7),
            scored(100.0, 100.0, 110.0, 110.0, 0.5),
        ];
        assert_eq!(confidences(&deduplicate(boxes, 0.5)), vec![0.9, 0.5]);
    }

    #[test]
    fn edge_branch_fragment_is_dropped_but_neighbour_stays() {
        let boxes = vec![
            scored(0.0, 0.0, 100.0, 100.0, 0.6),
            scored(40.0, 90.0, 60.0, 110.0, 0.35),
            scored(95.0, 0.0, 160.0, 65.0, 0.5),
        ];
        assert_eq!(confidences(&deduplicate(boxes, 0.35)), vec![0.6, 0.5]);
    }

    #[test]
    fn ids_follow_image_model_sequence() {
        let detections = to_detections(
            vec![scored(0.0, 0.0, 1.0, 1.0, 0.9)],
            "DJI_0042",
            "deepforest",
        );
        assert_eq!(detections[0].detection_id, "DJI_0042-deepforest-0001");
    }

    #[test]
    fn stub_detects_nothing_and_never_calls_the_model() {
        let photo = RgbImage::new(8, 8);
        let settings = DetectorSettings {
            detector: Detector::Stub,
            iou_threshold: 0.35,
            gsd_cm: 2.0,
        };
        let output = detect_trees(&photo, "img", settings, |_, _| {
            panic!("stub must not run the model")
        })
        .unwrap();
        assert!(output.detections.is_empty());
        assert_eq!(output.model_name, "stub");
    }

    #[test]
    fn deepforest_boxes_are_mapped_filtered_and_deduplicated() {
        // Textured green crown at (40..80, 40..80) on flat bright ground.
        let photo = RgbImage::from_fn(200, 200, |x, y| {
            let crown = (40..80).contains(&x) && (40..80).contains(&y);
            match (crown, (x + y) % 2 == 0) {
                (true, true) => Rgb([30, 90, 25]),
                (true, false) => Rgb([90, 170, 70]),
                (false, _) => Rgb([200, 190, 170]),
            }
        });
        let settings = DetectorSettings {
            detector: Detector::DeepForest,
            iou_threshold: 0.35,
            gsd_cm: 10.0,
        };
        let predict = |enhanced: &RgbImage, views: &[View]| {
            assert_eq!(enhanced.dimensions(), (200, 200));
            Ok(views
                .iter()
                .map(|view| {
                    let s = view.scale;
                    // Every view finds the crown; the first one also boxes bare ground.
                    let mut rows = vec![[40.0 * s, 40.0 * s, 80.0 * s, 80.0 * s, 0.8]];
                    if view.level == 0 && view.tiled && view.flip == crate::views::Flip::None {
                        rows.push([120.0 * s, 120.0 * s, 160.0 * s, 160.0 * s, 0.9]);
                    }
                    rows
                })
                .collect())
        };
        let output = detect_trees(&photo, "img", settings, predict).unwrap();
        assert_eq!(output.detections.len(), 1, "{:?}", output.detections);
        assert_eq!(output.detections[0].detection_id, "img-deepforest-0001");
    }

    #[test]
    fn min_crown_size_follows_resolution() {
        assert_eq!(min_crown_px(2.0), 80);
        assert_eq!(min_crown_px(10.0), 24);
    }
}
