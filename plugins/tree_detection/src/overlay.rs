//! The `detection_overlay` artifact: the photo with the AOI, crown boxes
//! (green for leafy crowns, orange for dry ones), centers, confidence labels
//! and a summary bar. Rendering is a pipeline of steps that each take the
//! canvas and return it.

use image::{Rgb, RgbImage, RgbaImage};
use rayon::prelude::*;
use serde::Deserialize;

use crate::canopy::{core_green_ratio, Window};
use crate::draw::{blend, draw_text, fill_circle, fill_rect, stroke_rect, text_size, thick_line};
use crate::error::{PluginError, Result};
use crate::geometry::Polygon;
use crate::location::geo_to_pixel;
use crate::model::{GeoCoordinate, ImageGeoreference, LocatedTree};

const TINT_ALPHA: f64 = 0.14;
/// Photos up to this short side are drawn at scale 1; larger ones scale up.
const REFERENCE_SIDE_PX: f64 = 1200.0;

/// The `overlay` section of `config.yaml`. Colours are RGB.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OverlayStyle {
    pub box_color_rgb: [u8; 3],
    pub dry_box_color_rgb: [u8; 3],
    /// Crowns whose core has a smaller share of green pixels are drawn as dry.
    pub dry_green_ratio_threshold: f64,
    pub center_color_rgb: [u8; 3],
    pub aoi_color_rgb: [u8; 3],
    pub label_bg_rgb: [u8; 3],
    pub label_fg_rgb: [u8; 3],
    pub line_thickness: u32,
    pub show_confidence: bool,
    pub show_summary_bar: bool,
}

impl Default for OverlayStyle {
    fn default() -> Self {
        Self {
            box_color_rgb: [55, 195, 55],
            dry_box_color_rgb: [255, 140, 30],
            dry_green_ratio_threshold: 0.25,
            center_color_rgb: [255, 230, 0],
            aoi_color_rgb: [255, 180, 0],
            label_bg_rgb: [20, 20, 20],
            label_fg_rgb: [255, 255, 255],
            line_thickness: 3,
            show_confidence: false,
            show_summary_bar: false,
        }
    }
}

/// Read the overlay style from `config.yaml` text; missing keys keep their defaults.
pub fn parse_overlay_style(config_yaml: &str) -> Result<OverlayStyle> {
    #[derive(Deserialize)]
    struct Config {
        #[serde(default)]
        overlay: OverlayStyle,
    }
    serde_yaml::from_str::<Config>(config_yaml)
        .map(|config| config.overlay)
        .map_err(|e| PluginError::InvalidInput(format!("Invalid config.yaml: {e}")))
}

/// Sizes derived from the photo resolution, so marks stay readable on large photos.
struct Metrics {
    scale: f64,
    thickness: i64,
    label_text: i64,
    summary_text: i64,
}

impl Metrics {
    fn of(photo: &RgbImage, style: &OverlayStyle) -> Self {
        let scale = (f64::from(photo.width().min(photo.height())) / REFERENCE_SIDE_PX).max(1.0);
        Self {
            scale,
            thickness: ((f64::from(style.line_thickness) * scale).round() as i64).max(2),
            label_text: ((1.5 * scale).round() as i64).max(1),
            summary_text: ((2.0 * scale).round() as i64).max(2),
        }
    }
}

struct Mark<'a> {
    tree: &'a LocatedTree,
    corners: ((i64, i64), (i64, i64)),
    dry: bool,
}

impl Mark<'_> {
    fn color(&self, style: &OverlayStyle) -> Rgb<u8> {
        Rgb(if self.dry {
            style.dry_box_color_rgb
        } else {
            style.box_color_rgb
        })
    }
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      Classifies crowns as dry vs leafy from core green-foliage pixel share (ExG/HSV).
fn is_dry(photo: &RgbImage, tree: &LocatedTree, threshold: f64) -> bool {
    Window::of(&tree.detection.bbox, photo.dimensions())
        .is_some_and(|window| core_green_ratio(photo, window) < threshold)
}

fn mark<'a>(photo: &RgbImage, tree: &'a LocatedTree, style: &OverlayStyle) -> Mark<'a> {
    let b = &tree.detection.bbox;
    let round = |v: f64| v.round() as i64;
    Mark {
        tree,
        corners: (
            (round(b.x_min), round(b.y_min)),
            (round(b.x_max), round(b.y_max)),
        ),
        dry: is_dry(photo, tree, style.dry_green_ratio_threshold),
    }
}

fn with_aoi(
    mut canvas: RgbImage,
    aoi: &[Polygon],
    georef: &ImageGeoreference,
    color: Rgb<u8>,
    thickness: i64,
) -> RgbImage {
    let to_pixel = |&(longitude, latitude): &(f64, f64)| {
        let (x, y) = geo_to_pixel(
            GeoCoordinate {
                latitude,
                longitude,
            },
            georef,
        );
        (x.round() as i64, y.round() as i64)
    };
    for ring in aoi.iter().flatten() {
        let points: Vec<(i64, i64)> = ring.iter().map(to_pixel).collect();
        for edge in points.windows(2) {
            thick_line(&mut canvas, edge[0], edge[1], thickness, color);
        }
    }
    canvas
}

/// Faint fill inside every box, so crowns stand out at a glance.
fn tinted(canvas: RgbImage, marks: &[Mark], style: &OverlayStyle) -> RgbImage {
    if marks.is_empty() {
        return canvas;
    }
    let mut tint = canvas.clone();
    for m in marks {
        fill_rect(&mut tint, m.corners.0, m.corners.1, m.color(style));
    }
    blend(&canvas, &tint, TINT_ALPHA)
}

fn with_boxes(
    mut canvas: RgbImage,
    marks: &[Mark],
    style: &OverlayStyle,
    metrics: &Metrics,
) -> RgbImage {
    let (label_bg, label_fg) = (Rgb(style.label_bg_rgb), Rgb(style.label_fg_rgb));
    for m in marks {
        let ((x1, y1), (x2, y2)) = m.corners;
        stroke_rect(
            &mut canvas,
            (x1, y1),
            (x2, y2),
            metrics.thickness,
            m.color(style),
        );
        let radius = (metrics.thickness + 1).max(3);
        fill_circle(
            &mut canvas,
            ((x1 + x2) / 2, (y1 + y2) / 2),
            radius,
            Rgb(style.center_color_rgb),
        );

        if style.show_confidence {
            let confidence = m.tree.detection.confidence;
            let label = if m.dry {
                format!("Dry {confidence:.2}")
            } else {
                format!("{confidence:.2}")
            };
            let (tw, th) = text_size(&label, metrics.label_text);
            let pad = metrics.label_text * 2;
            let top = (y1 - th - 2 * pad).max(0);
            fill_rect(
                &mut canvas,
                (x1, top),
                (x1 + tw + 2 * pad, top + th + 2 * pad),
                label_bg,
            );
            draw_text(
                &mut canvas,
                (x1 + pad, top + pad),
                &label,
                metrics.label_text,
                label_fg,
            );
        }
    }
    canvas
}

fn summary_line(marks: &[Mark], model_name: &str) -> String {
    let total = marks.len();
    let dry = marks.iter().filter(|m| m.dry).count();
    let avg_confidence = if total == 0 {
        0.0
    } else {
        marks
            .iter()
            .map(|m| m.tree.detection.confidence)
            .sum::<f64>()
            / total as f64
    };
    let model = if model_name.is_empty() {
        String::new()
    } else {
        format!(" | Model: {model_name}")
    };
    format!(
        "Trees: {total} (Leafy: {}, Dry: {dry}) | Avg conf: {avg_confidence:.2}{model}",
        total - dry
    )
}

/// Largest scale up to `preferred` at which `text` fits in `max_width` px (at least 1).
fn fit_text_scale(text: &str, preferred: i64, max_width: i64) -> i64 {
    (1..=preferred)
        .rev()
        .find(|&scale| text_size(text, scale).0 <= max_width)
        .unwrap_or(1)
}

fn with_summary(
    mut canvas: RgbImage,
    text: &str,
    style: &OverlayStyle,
    metrics: &Metrics,
) -> RgbImage {
    let pad = (12.0 * metrics.scale).round() as i64;
    let text_scale = fit_text_scale(
        text,
        metrics.summary_text,
        i64::from(canvas.width()) - 2 * pad,
    );
    let (width, height) = text_size(text, text_scale);
    fill_rect(
        &mut canvas,
        (0, 0),
        (width + 2 * pad, height + 2 * pad),
        Rgb(style.label_bg_rgb),
    );
    draw_text(
        &mut canvas,
        (pad, pad),
        text,
        text_scale,
        Rgb(style.label_fg_rgb),
    );
    canvas
}

/// Boolean mask of pixels inside any AOI polygon, projected through `georef`.
// Ref: Liu et al. (2022), Drones 6(2), 30 (https://doi.org/10.3390/drones6020030)
//      Projects WGS84 AOI rings to rotated pixel coordinates and rasterizes membership.
fn aoi_pixel_mask(
    aoi: &[Polygon],
    georef: &ImageGeoreference,
    (width, height): (u32, u32),
) -> Vec<bool> {
    let (w, h) = (width as usize, height as usize);
    let to_pixel = |&(longitude, latitude): &(f64, f64)| {
        geo_to_pixel(
            GeoCoordinate {
                latitude,
                longitude,
            },
            georef,
        )
    };
    aoi.iter()
        .map(|polygon| {
            let rings_px: Vec<Vec<(f64, f64)>> = polygon
                .iter()
                .map(|ring| ring.iter().map(to_pixel).collect())
                .collect();
            aap_geo::pixel_polygon_mask(w, h, &rings_px)
        })
        .reduce(|acc, poly| acc.into_iter().zip(poly).map(|(a, b)| a || b).collect())
        .unwrap_or_else(|| vec![false; w * h])
}

/// Convert the rendered RGB canvas to RGBA; when an AOI is set, pixels outside
/// the AOI that were not drawn over (outline/boxes/labels) become transparent.
fn to_rgba(canvas: &RgbImage, photo: &RgbImage, aoi_mask: Option<&[bool]>) -> RgbaImage {
    let (width, height) = canvas.dimensions();
    let pixels: Vec<u8> = match aoi_mask {
        None => canvas
            .as_raw()
            .par_chunks_exact(3)
            .flat_map_iter(|p| [p[0], p[1], p[2], 255])
            .collect(),
        Some(mask) => canvas
            .as_raw()
            .par_chunks_exact(3)
            .zip(photo.as_raw().par_chunks_exact(3))
            .zip(mask.par_iter())
            .flat_map_iter(|((c, orig), &inside)| {
                let alpha = if inside || c != orig { 255 } else { 0 };
                [c[0], c[1], c[2], alpha]
            })
            .collect(),
    };
    RgbaImage::from_raw(width, height, pixels).expect("RGBA buffer matches dimensions")
}

/// Draw the detections over a copy of the original photo.
/// When `aoi` is `Some`, pixels outside the AOI polygon are transparent (`alpha = 0`).
pub fn render_overlay(
    photo: &RgbImage,
    trees: &[LocatedTree],
    georef: &ImageGeoreference,
    aoi: Option<&[Polygon]>,
    model_name: &str,
    style: &OverlayStyle,
) -> RgbaImage {
    let metrics = Metrics::of(photo, style);
    // Classify on the untouched photo, before anything is drawn over it.
    let marks: Vec<Mark> = trees
        .par_iter()
        .map(|tree| mark(photo, tree, style))
        .collect();

    let canvas = match aoi {
        Some(polygons) => with_aoi(
            photo.clone(),
            polygons,
            georef,
            Rgb(style.aoi_color_rgb),
            metrics.thickness + 1,
        ),
        None => photo.clone(),
    };
    let canvas = with_boxes(tinted(canvas, &marks, style), &marks, style, &metrics);
    let canvas = if style.show_summary_bar {
        with_summary(canvas, &summary_line(&marks, model_name), style, &metrics)
    } else {
        canvas
    };
    let mask = aoi.map(|polygons| aoi_pixel_mask(polygons, georef, photo.dimensions()));
    to_rgba(&canvas, photo, mask.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BBox, Detection};
    use image::Rgba;

    fn tree(x: f64, confidence: f64) -> LocatedTree {
        LocatedTree {
            detection: Detection {
                detection_id: "t".into(),
                bbox: BBox {
                    x_min: x,
                    y_min: 40.0,
                    x_max: x + 30.0,
                    y_max: 70.0,
                },
                confidence,
            },
            center: GeoCoordinate {
                latitude: 0.0,
                longitude: 0.0,
            },
            area_m2: 1.0,
        }
    }

    fn georef() -> ImageGeoreference {
        ImageGeoreference {
            center: GeoCoordinate {
                latitude: 0.0,
                longitude: 0.0,
            },
            gsd_m: 0.1,
            width_px: 200,
            height_px: 120,
            rotation_deg: 0.0,
        }
    }

    #[test]
    fn config_yaml_in_the_plugin_folder_parses() {
        let text =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/config.yaml")).unwrap();
        assert_eq!(parse_overlay_style(&text).unwrap(), OverlayStyle::default());
    }

    #[test]
    fn unknown_style_keys_are_rejected() {
        assert!(parse_overlay_style("overlay:\n  box_color_bgr: [1, 2, 3]\n").is_err());
        assert_eq!(parse_overlay_style("{}").unwrap(), OverlayStyle::default());
    }

    #[test]
    fn leafy_and_dry_crowns_are_told_apart() {
        // Left half green foliage, right half brown soil.
        let photo = RgbImage::from_fn(200, 120, |x, _| {
            if x < 100 {
                Rgb([40, 150, 40])
            } else {
                Rgb([150, 110, 70])
            }
        });
        let trees = [tree(20.0, 0.9), tree(140.0, 0.6)];
        let style = OverlayStyle::default();
        let marks: Vec<Mark> = trees.iter().map(|t| mark(&photo, t, &style)).collect();
        assert_eq!(
            marks.iter().map(|m| m.dry).collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(
            summary_line(&marks, "deepforest"),
            "Trees: 2 (Leafy: 1, Dry: 1) | Avg conf: 0.75 | Model: deepforest"
        );
    }

    #[test]
    fn summary_text_shrinks_to_fit_the_photo() {
        assert_eq!(fit_text_scale("0123456789", 4, 400), 4);
        assert_eq!(fit_text_scale("0123456789", 4, 100), 1);
        assert_eq!(fit_text_scale("0123456789", 4, 10), 1);
    }

    #[test]
    fn overlay_keeps_size_and_draws_boxes_without_touching_the_photo() {
        let photo = RgbImage::from_pixel(200, 120, Rgb([40, 150, 40]));
        let aoi = vec![vec![vec![
            (-0.0001, 0.0001),
            (0.0001, 0.0001),
            (0.0001, -0.0001),
            (-0.0001, 0.0001),
        ]]];
        let style = OverlayStyle {
            show_summary_bar: false,
            ..OverlayStyle::default()
        };
        let overlay = render_overlay(
            &photo,
            &[tree(20.0, 0.9)],
            &georef(),
            Some(&aoi),
            "deepforest",
            &style,
        );
        assert_eq!(overlay.dimensions(), photo.dimensions());
        let [r, g, b] = style.box_color_rgb;
        assert_eq!(*overlay.get_pixel(20, 55), Rgba([r, g, b, 255]));
        assert_eq!(*photo.get_pixel(20, 55), Rgb([40, 150, 40]));
    }

    #[test]
    fn overlay_is_transparent_outside_aoi_and_opaque_inside() {
        let photo = RgbImage::from_pixel(200, 120, Rgb([40, 150, 40]));
        // Small centered AOI (~4x4 m around (0, 0) on a 20x12 m photo).
        let aoi = vec![vec![vec![
            (-0.00002, 0.00002),
            (0.00002, 0.00002),
            (0.00002, -0.00002),
            (-0.00002, -0.00002),
            (-0.00002, 0.00002),
        ]]];
        let style = OverlayStyle {
            show_summary_bar: false,
            ..OverlayStyle::default()
        };
        let overlay = render_overlay(&photo, &[], &georef(), Some(&aoi), "deepforest", &style);
        assert_eq!(
            overlay.get_pixel(5, 5).0[3],
            0,
            "outside AOI must be transparent"
        );
        assert_eq!(
            overlay.get_pixel(100, 60).0[3],
            255,
            "inside AOI must remain opaque"
        );
    }
}
