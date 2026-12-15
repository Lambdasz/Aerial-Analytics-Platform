//! What DeepForest does around its RetinaNet, so the model can run through
//! ONNX Runtime ([`crate::onnx`]) instead of Python.
//!
//! The exported graph (`training/export_onnx.py`) already holds everything
//! inside `model.forward`: normalisation, the resize to an 800 px short side,
//! box decoding, the score threshold, per-image NMS and the 100-box cap. This
//! module reproduces DeepForest 2.1's code around it:
//!
//! - `predict_image`: one pass over the whole view, pixels scaled to 0..1.
//! - `predict_tile`: 400 px windows with 40 % overlap (the `slidingwindow`
//!   package's grid), boxes moved back to view pixels and truncated to whole
//!   pixels, then one NMS over all windows at IoU 0.15 (`predict.mosiac`).
//!
//! Pure: the model is the `run` argument of [`predict_views`].

use image::imageops::{flip_horizontal, flip_vertical};
use image::RgbImage;

use crate::error::Result;
use crate::imaging::rescaled;
use crate::views::{Flip, RawRow, View};

/// DeepForest tile size and overlap for tiled views.
pub const PATCH_PX: u32 = 400;
pub const PATCH_OVERLAP: f64 = 0.40;
/// `predict_tile`'s default `iou_threshold` for merging windows.
pub const MOSAIC_IOU: f64 = 0.15;

/// One sliding window, in view pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Window offsets along one side: every `step` from 0, plus the last one
/// that still fits, so the side is fully covered.
fn offsets(length: u32, window: u32, overlap: f64) -> Vec<u32> {
    let step = (window - (f64::from(window) * overlap).floor() as u32).max(1);
    let last = length - window;
    let stepped = (0..=last).step_by(step as usize);
    let needs_last = last % step != 0;
    stepped.chain(needs_last.then_some(last)).collect()
}

/// `slidingwindow.generate` for a `width` x `height` view: square windows of
/// `size` (clipped to the view), column by column.
// Ref: Gan et al. (2023), Remote Sensing 15(3), 778 (https://doi.org/10.3390/rs15030778)
//      400 px sliding-window tiling with 40% overlap for UAV RGB DeepForest inference.
pub fn sliding_windows(width: u32, height: u32, size: u32, overlap: f64) -> Vec<Window> {
    let (window_w, window_h) = (size.min(width), size.min(height));
    let ys = offsets(height, window_h, overlap);
    offsets(width, window_w, overlap)
        .into_iter()
        .flat_map(|x| {
            ys.iter().map(move |&y| Window {
                x,
                y,
                width: window_w,
                height: window_h,
            })
        })
        .collect()
}

/// A region of the image as the model input: planar RGB (CHW), 0..1.
pub fn to_chw(image: &RgbImage, window: Window) -> Vec<f32> {
    let plane = (window.width * window.height) as usize;
    let mut chw = vec![0.0_f32; 3 * plane];
    for row in 0..window.height {
        for col in 0..window.width {
            let pixel = image.get_pixel(window.x + col, window.y + row).0;
            let index = (row * window.width + col) as usize;
            for (channel, value) in pixel.into_iter().enumerate() {
                chw[channel * plane + index] = f32::from(value) / 255.0;
            }
        }
    }
    chw
}

fn row_iou(a: &RawRow, b: &RawRow) -> f64 {
    let area = |r: &RawRow| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = w * h;
    let union = area(a) + area(b) - inter;
    if union > 0.0 {
        inter / union
    } else {
        0.0
    }
}

/// `torchvision.ops.nms`: most confident first, a box overlapping a kept one
/// by more than `iou_threshold` is dropped.
// Ref: Zheng et al. (2023), arXiv:2310.13481 — greedy confidence-ordered IoU NMS.
pub fn nms(mut rows: Vec<RawRow>, iou_threshold: f64) -> Vec<RawRow> {
    rows.sort_by(|a, b| b[4].total_cmp(&a[4]));
    rows.into_iter().fold(Vec::new(), |mut kept, row| {
        if kept.iter().all(|k| row_iou(k, &row) <= iou_threshold) {
            kept.push(row);
        }
        kept
    })
}

/// `predict.mosiac`: window boxes moved to view pixels, truncated to whole
/// pixels like DeepForest's `astype(int)`, then merged by NMS.
// Ref: Gan et al. (2023), Remote Sensing 15(3), 778 (https://doi.org/10.3390/rs15030778)
//      Cross-tile mosaic box projection and IoU 0.15 deduplication.
pub fn mosaic(per_window: Vec<(Window, Vec<RawRow>)>, iou_threshold: f64) -> Vec<RawRow> {
    let rows: Vec<RawRow> = per_window
        .into_iter()
        .flat_map(|(window, rows)| {
            let (dx, dy) = (f64::from(window.x), f64::from(window.y));
            rows.into_iter().map(move |[x0, y0, x1, y1, score]| {
                [
                    (x0 + dx).trunc(),
                    (y0 + dy).trunc(),
                    (x1 + dx).trunc(),
                    (y1 + dy).trunc(),
                    score,
                ]
            })
        })
        .collect();
    if rows.len() <= 1 {
        rows
    } else {
        nms(rows, iou_threshold)
    }
}

fn flipped(image: &RgbImage, flip: Flip) -> RgbImage {
    match flip {
        Flip::None => image.clone(),
        Flip::Horizontal => flip_horizontal(image),
        Flip::Vertical => flip_vertical(image),
    }
}

/// Run the model on one prepared view image, tiled or whole.
fn predict_view(
    image: &RgbImage,
    tiled: bool,
    run: &mut impl FnMut(Vec<f32>, u32, u32) -> Result<Vec<RawRow>>,
) -> Result<Vec<RawRow>> {
    let (width, height) = image.dimensions();
    let whole = Window {
        x: 0,
        y: 0,
        width,
        height,
    };
    if !tiled {
        return run(to_chw(image, whole), width, height);
    }
    let per_window = sliding_windows(width, height, PATCH_PX, PATCH_OVERLAP)
        .into_iter()
        .map(|w| run(to_chw(image, w), w.width, w.height).map(|rows| (w, rows)))
        .collect::<Result<Vec<_>>>()?;
    Ok(mosaic(per_window, MOSAIC_IOU))
}

/// DeepForest on every view of the enhanced photo: raw boxes per view, in
/// view pixels and view order. `run(chw, width, height)` is one model pass;
/// `on_view` hears `(done, total)` after each view. Each pyramid level is
/// resized once (views come grouped by level).
pub fn predict_views(
    enhanced: &RgbImage,
    views: &[View],
    mut run: impl FnMut(Vec<f32>, u32, u32) -> Result<Vec<RawRow>>,
    mut on_view: impl FnMut(usize, usize),
) -> Result<Vec<Vec<RawRow>>> {
    let mut level: Option<(usize, RgbImage)> = None;
    views
        .iter()
        .enumerate()
        .map(|(index, view)| {
            if level.as_ref().is_none_or(|(at, _)| *at != view.level) {
                level = Some((view.level, rescaled(enhanced, view.scale)));
            }
            let scaled = &level.as_ref().expect("level image was just set").1;
            let rows = predict_view(&flipped(scaled, view.flip), view.tiled, &mut run)?;
            on_view(index + 1, views.len());
            Ok(rows)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::plan_views;
    use image::Rgb;

    fn starts(windows: &[Window]) -> Vec<(u32, u32)> {
        windows.iter().map(|w| (w.x, w.y)).collect()
    }

    #[test]
    fn windows_follow_slidingwindow() {
        // 1000 px with 400 px windows and 40 % overlap: step 240, last 600.
        let windows = sliding_windows(1000, 400, 400, 0.4);
        assert_eq!(starts(&windows), vec![(0, 0), (240, 0), (480, 0), (600, 0)]);
        // Column by column: every y for one x before the next x.
        let grid = sliding_windows(640, 640, 400, 0.4);
        assert_eq!(starts(&grid), vec![(0, 0), (0, 240), (240, 0), (240, 240)]);
        // A view smaller than a window is one clipped window.
        let small = sliding_windows(300, 500, 400, 0.4);
        assert_eq!(starts(&small), vec![(0, 0), (0, 100)]);
        assert!(small.iter().all(|w| (w.width, w.height) == (300, 400)));
    }

    #[test]
    fn chw_is_planar_and_scaled_to_one() {
        let image = RgbImage::from_fn(3, 2, |x, y| Rgb([x as u8 * 100, y as u8 * 255, 51]));
        let window = Window {
            x: 1,
            y: 0,
            width: 2,
            height: 2,
        };
        let chw = to_chw(&image, window);
        assert_eq!(chw.len(), 12);
        assert_eq!(
            &chw[0..4],
            &[100.0 / 255.0, 200.0 / 255.0, 100.0 / 255.0, 200.0 / 255.0]
        );
        assert_eq!(&chw[4..8], &[0.0, 0.0, 1.0, 1.0]);
        assert!(chw[8..].iter().all(|&v| (v - 0.2).abs() < 1e-6));
    }

    #[test]
    fn nms_keeps_the_most_confident_of_overlapping_boxes() {
        let rows = vec![
            [0.0, 0.0, 10.0, 10.0, 0.5],
            [1.0, 1.0, 11.0, 11.0, 0.9],
            [50.0, 50.0, 60.0, 60.0, 0.3],
        ];
        assert_eq!(
            nms(rows, 0.15),
            vec![[1.0, 1.0, 11.0, 11.0, 0.9], [50.0, 50.0, 60.0, 60.0, 0.3]]
        );
    }

    #[test]
    fn mosaic_moves_truncates_and_merges_window_boxes() {
        let window = |x, y| Window {
            x,
            y,
            width: 400,
            height: 400,
        };
        let merged = mosaic(
            vec![
                (window(0, 0), vec![[250.7, 10.2, 300.9, 60.5, 0.8]]),
                // The same crown seen from the next window.
                (window(240, 0), vec![[11.0, 10.0, 61.0, 60.0, 0.6]]),
                (window(240, 240), vec![[5.5, 5.5, 20.0, 20.0, 0.4]]),
            ],
            MOSAIC_IOU,
        );
        assert_eq!(
            merged,
            vec![
                [250.0, 10.0, 300.0, 60.0, 0.8],
                [245.0, 245.0, 260.0, 260.0, 0.4]
            ]
        );
    }

    #[test]
    fn views_get_tiles_or_whole_frames_of_their_own_size() {
        let photo = RgbImage::from_fn(1000, 500, |x, _| Rgb([(x % 256) as u8, 0, 0]));
        let views = plan_views(&[0.5, 1.0]);
        let mut calls = Vec::new();
        let mut progress = Vec::new();
        let rows = predict_views(
            &photo,
            &views,
            |chw, w, h| {
                assert_eq!(chw.len(), (3 * w * h) as usize);
                calls.push((w, h));
                Ok(vec![[1.0, 1.0, 5.0, 5.0, 0.5]])
            },
            |done, total| progress.push((done, total)),
        )
        .unwrap();
        assert_eq!(rows.len(), views.len());
        assert_eq!(progress.last(), Some(&(views.len(), views.len())));
        // Level 0 (500 x 250): two clipped windows per tiled view, then the whole frame.
        assert_eq!(&calls[..4], &[(400, 250); 4]);
        assert_eq!(calls[4], (500, 250));
        assert!(calls.contains(&(1000, 500)), "full frame at level 1");
        assert!(calls.contains(&(400, 400)));
    }

    #[test]
    fn mirrored_views_see_mirrored_pixels() {
        let photo = RgbImage::from_fn(10, 6, |x, _| Rgb([x as u8, 0, 0]));
        let views = [View {
            level: 0,
            scale: 1.0,
            flip: Flip::Horizontal,
            tiled: false,
        }];
        predict_views(
            &photo,
            &views,
            |chw, _, _| {
                assert_eq!(chw[0], 9.0 / 255.0, "first pixel is the photo's last one");
                Ok(Vec::new())
            },
            |_, _| {},
        )
        .unwrap();
    }
}
