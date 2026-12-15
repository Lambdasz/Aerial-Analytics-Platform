//! Test-time augmentation plan for DeepForest: which scaled/flipped views of
//! the photo the model sees, and how their boxes map back to the photo.
//! Pure: plans and coordinate maths only, no pixels.

use crate::model::{BBox, ScoredBox};

/// Resolution the released DeepForest model was trained at.
pub const DEEPFOREST_GSD_CM: f64 = 10.0;
pub const SCALE_LIMITS: (f64, f64) = (0.08, 4.0);
/// Huge crowns (0.45x), medium crowns (0.75x, 1.20x), small or dense crowns (1.60x).
const PYRAMID_FACTORS: [f64; 4] = [0.45, 0.75, 1.20, 1.60];
const CONFIDENCE_DECIMALS: i32 = 3;

/// Raw model output: `[x_min, y_min, x_max, y_max, score]` in view pixels.
pub type RawRow = [f64; 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flip {
    None,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Position of `scale` in the pyramid; views sharing it share one resize.
    pub level: usize,
    pub scale: f64,
    pub flip: Flip,
    /// Tiled prediction (400 px patches) or one pass over the whole frame.
    pub tiled: bool,
}

/// Resize factor that brings a photo to DeepForest's training resolution.
// Ref: Gan et al. (2023), Remote Sensing 15(3), 778 (https://doi.org/10.3390/rs15030778)
//      Rescaling UAV RGB imagery toward DeepForest's 10 cm/px training resolution.
pub fn deepforest_scale(gsd_cm: f64) -> f64 {
    let (low, high) = SCALE_LIMITS;
    (gsd_cm / DEEPFOREST_GSD_CM).clamp(low, high)
}

fn round_to(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
}

/// Distinct pyramid scales around the training resolution, in pyramid order.
// Ref: Zheng et al. (2023), arXiv:2310.13481 — multi-scale crown pyramid for heterogeneous canopies.
pub fn pyramid_scales(gsd_cm: f64) -> Vec<f64> {
    let (low, high) = SCALE_LIMITS;
    let base = deepforest_scale(gsd_cm);
    PYRAMID_FACTORS
        .iter()
        .map(|factor| round_to(base * factor, 3).clamp(low, high))
        .fold(Vec::new(), |mut scales, scale| {
            if !scales.contains(&scale) {
                scales.push(scale);
            }
            scales
        })
}

/// Every level gets a tiled pass and a mirrored one. The two coarse levels
/// add a whole-frame pass that catches crowns larger than a tile, and the
/// second level a vertical flip (nadir crowns look the same either way up).
pub fn plan_views(scales: &[f64]) -> Vec<View> {
    scales
        .iter()
        .enumerate()
        .flat_map(|(level, &scale)| {
            let view = |flip, tiled| View {
                level,
                scale,
                flip,
                tiled,
            };
            [
                Some(view(Flip::None, true)),
                Some(view(Flip::Horizontal, true)),
                (level <= 1).then(|| view(Flip::None, false)),
                (level == 1).then(|| view(Flip::Vertical, true)),
            ]
            .into_iter()
            .flatten()
        })
        .collect()
}

/// Map one model box from a view of size `view_size` back to photo pixels.
/// Degenerate boxes are dropped; confidence is clamped and rounded.
pub fn to_photo(row: RawRow, view: &View, (view_w, view_h): (u32, u32)) -> Option<ScoredBox> {
    let [x_min, y_min, x_max, y_max, score] = row;
    let (w, h) = (f64::from(view_w), f64::from(view_h));
    let (x_min, y_min, x_max, y_max) = match view.flip {
        Flip::None => (x_min, y_min, x_max, y_max),
        Flip::Horizontal => (w - x_max, y_min, w - x_min, y_max),
        Flip::Vertical => (x_min, h - y_max, x_max, h - y_min),
    };
    (x_max > x_min && y_max > y_min).then(|| ScoredBox {
        bbox: BBox {
            x_min: x_min / view.scale,
            y_min: y_min / view.scale,
            x_max: x_max / view.scale,
            y_max: y_max / view.scale,
        },
        confidence: round_to(score.clamp(0.0, 1.0), CONFIDENCE_DECIMALS),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(flip: Flip, scale: f64) -> View {
        View {
            level: 0,
            scale,
            flip,
            tiled: true,
        }
    }

    #[test]
    fn training_resolution_is_left_alone_and_others_are_clamped() {
        assert_eq!(deepforest_scale(DEEPFOREST_GSD_CM), 1.0);
        assert_eq!(deepforest_scale(5.0), 0.5);
        assert_eq!(deepforest_scale(0.01), SCALE_LIMITS.0);
        assert_eq!(deepforest_scale(1000.0), SCALE_LIMITS.1);
    }

    #[test]
    fn pyramid_drops_scales_that_collapse_onto_a_limit() {
        assert_eq!(pyramid_scales(10.0), vec![0.45, 0.75, 1.2, 1.6]);
        assert_eq!(pyramid_scales(0.1), vec![SCALE_LIMITS.0, 0.096, 0.128]);
    }

    #[test]
    fn plan_has_full_frame_on_coarse_levels_and_one_vertical_flip() {
        let views = plan_views(&[0.1, 0.2, 0.3]);
        assert_eq!(views.len(), 3 + 4 + 2);
        assert_eq!(views.iter().filter(|v| !v.tiled).count(), 2);
        assert_eq!(
            views
                .iter()
                .filter(|v| v.flip == Flip::Vertical)
                .map(|v| v.level)
                .collect::<Vec<_>>(),
            vec![1]
        );
    }

    #[test]
    fn boxes_return_to_photo_pixels() {
        let photo = to_photo(
            [10.0, 20.0, 30.0, 40.0, 0.876_54],
            &view(Flip::None, 0.5),
            (100, 100),
        )
        .unwrap();
        assert_eq!(
            photo.bbox,
            BBox {
                x_min: 20.0,
                y_min: 40.0,
                x_max: 60.0,
                y_max: 80.0
            }
        );
        assert_eq!(photo.confidence, 0.877);
    }

    #[test]
    fn flipped_boxes_are_mirrored_back() {
        let h = to_photo(
            [0.0, 0.0, 10.0, 5.0, 0.9],
            &view(Flip::Horizontal, 1.0),
            (100, 50),
        )
        .unwrap();
        assert_eq!((h.bbox.x_min, h.bbox.x_max), (90.0, 100.0));
        let v = to_photo(
            [0.0, 0.0, 10.0, 5.0, 0.9],
            &view(Flip::Vertical, 1.0),
            (100, 50),
        )
        .unwrap();
        assert_eq!((v.bbox.y_min, v.bbox.y_max), (45.0, 50.0));
    }

    #[test]
    fn degenerate_boxes_are_dropped() {
        assert_eq!(
            to_photo(
                [10.0, 10.0, 10.0, 30.0, 0.9],
                &view(Flip::None, 1.0),
                (50, 50)
            ),
            None
        );
    }
}
