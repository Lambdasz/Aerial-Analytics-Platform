//! Pixel checks that reject model boxes which are not tree crowns: slivers,
//! bright or blue roofs, red/orange artificial objects, flat grass, bare dirt
//! and cast shadows. Pure functions over the original (unenhanced) photo.
//!
//! The thresholds were tuned against OpenCV, so grey, HSV and Laplacian here
//! follow OpenCV's 8-bit definitions.

use image::RgbImage;

const MAX_CROWN_ASPECT_RATIO: f64 = 2.4;
const MAX_CANOPY_BRIGHTNESS: f64 = 178.0;
const BLUE_DOMINANCE_MARGIN: f64 = 5.0;
const RED_ARTIFICIAL_MARGIN: f64 = 22.0;
const MIN_CANOPY_TEXTURE: f64 = 55.0;
const LOW_CONFIDENCE: f64 = 0.30;
const FLAT_GRASS_MAX_TEXTURE: f64 = 85.0;
const FLAT_GRASS_MIN_P10: f64 = 110.0;
/// Below this share of green pixels in its core, a crown is treated as dry.
pub const DRY_CORE_GREEN_RATIO: f64 = 0.16;
const MIN_DRY_CROWN_PX: u32 = 120;
const MIN_DRY_TEXTURE: f64 = 140.0;
const MIN_DRY_P90: f64 = 95.0;
const MAX_DRY_P10: f64 = 112.0;
const MIN_DRY_CONFIDENCE: f64 = 0.30;
const HIGH_DRY_CONFIDENCE: f64 = 0.42;

/// Integer pixel window `[x1, x2) x [y1, y2)` clipped to the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub x1: u32,
    pub y1: u32,
    pub x2: u32,
    pub y2: u32,
}

impl Window {
    /// Truncates like Python's `int()`; `None` when nothing is left after clipping.
    pub fn of(bbox: &crate::model::BBox, (width, height): (u32, u32)) -> Option<Self> {
        let clip = |v: f64, max: u32| (v.max(0.0) as u32).min(max);
        let window = Self {
            x1: clip(bbox.x_min, width),
            y1: clip(bbox.y_min, height),
            x2: clip(bbox.x_max, width),
            y2: clip(bbox.y_max, height),
        };
        (window.x2 > window.x1 && window.y2 > window.y1).then_some(window)
    }

    pub fn width(&self) -> u32 {
        self.x2 - self.x1
    }

    pub fn height(&self) -> u32 {
        self.y2 - self.y1
    }

    fn pixels<'a>(&self, image: &'a RgbImage) -> impl Iterator<Item = [u8; 3]> + 'a {
        let Self { x1, y1, x2, y2 } = *self;
        (y1..y2).flat_map(move |y| (x1..x2).map(move |x| image.get_pixel(x, y).0))
    }
}

/// OpenCV `RGB2GRAY` fixed-point luma (ITU-R BT.601: 0.299R + 0.587G + 0.114B).
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
fn gray([r, g, b]: [u8; 3]) -> u8 {
    ((u32::from(r) * 4899 + u32::from(g) * 9617 + u32::from(b) * 1868 + 8192) >> 14) as u8
}

/// OpenCV 8-bit HSV: H in 0..180, S and V in 0..255.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      HSV color-space vegetation discrimination for UAV RGB imagery.
pub fn hsv([r, g, b]: [u8; 3]) -> (i32, i32, i32) {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let v = r.max(g).max(b);
    let diff = v - r.min(g).min(b);
    let s = if v == 0 {
        0
    } else {
        (diff * (f64::from(255 << 12) / f64::from(v)).round() as i32 + (1 << 11)) >> 12
    };
    if diff == 0 {
        return (0, s, v);
    }
    let sector = if v == r {
        g - b
    } else if v == g {
        b - r + 2 * diff
    } else {
        r - g + 4 * diff
    };
    let h = (sector * (180.0 * f64::from(1 << 12) / (6.0 * f64::from(diff))).round() as i32
        + (1 << 11))
        >> 12;
    (if h < 0 { h + 180 } else { h }, s, v)
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      Excess Green Index (ExG = 2G - R - B) combined with HSV green foliage bounds.
fn is_green_foliage(pixel: [u8; 3]) -> bool {
    let (h, s, v) = hsv(pixel);
    let hsv_green = (33..=95).contains(&h) && s >= 35 && v >= 25;
    let [r, g, b] = pixel.map(f64::from);
    let exg_green = 2.0 * g - r - b >= 22.0 && g > r + 6.0 && g > b + 6.0;
    hsv_green || exg_green
}

/// Share of green foliage pixels in the central 60% of a window.
pub fn core_green_ratio(image: &RgbImage, window: Window) -> f64 {
    let dx = (f64::from(window.width()) * 0.2) as u32;
    let dy = (f64::from(window.height()) * 0.2) as u32;
    let core = Window {
        x1: window.x1 + dx,
        y1: window.y1 + dy,
        x2: (window.x2 - dx).max(window.x1 + 1),
        y2: (window.y2 - dy).max(window.y1 + 1),
    };
    if core.x2 <= core.x1 || core.y2 <= core.y1 {
        return 0.0;
    }
    let total = f64::from(core.width() * core.height());
    core.pixels(image).filter(|p| is_green_foliage(*p)).count() as f64 / total
}

/// Mean channel values and the share of green-dominant pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourStats {
    pub mean_rgb: [f64; 3],
    pub green_ratio: f64,
}

pub fn colour_stats(image: &RgbImage, window: Window) -> ColourStats {
    let total = f64::from(window.width() * window.height());
    let (sums, green) = window
        .pixels(image)
        .fold(([0.0; 3], 0usize), |(sums, green), p| {
            let [r, g, b] = p.map(f64::from);
            let dominant = g > r && g > b + 4.0;
            (
                [sums[0] + r, sums[1] + g, sums[2] + b],
                green + usize::from(dominant),
            )
        });
    ColourStats {
        mean_rgb: sums.map(|s| s / total),
        green_ratio: green as f64 / total,
    }
}

/// Grey-level texture: Laplacian variance and the 10th/90th percentiles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureStats {
    pub laplacian_variance: f64,
    pub p10: f64,
    pub p90: f64,
}

fn reflect_101(i: i64, n: i64) -> usize {
    if n == 1 {
        return 0;
    }
    let reflected = if i < 0 {
        -i
    } else if i >= n {
        2 * n - 2 - i
    } else {
        i
    };
    reflected as usize
}

/// Variance of the 3x3 Laplacian `[0 1 0; 1 -4 1; 0 1 0]` (OpenCV `ksize=1`, reflect-101 border).
// Ref: Gan et al. (2023), Remote Sensing 15(3), 778 (https://doi.org/10.3390/rs15030778)
//      4-neighbor Laplacian texture variance separates structured tree crowns from flat turf/soil.
fn laplacian_variance(plane: &[u8], width: usize, height: usize) -> f64 {
    let at = |x: i64, y: i64| {
        f64::from(plane[reflect_101(y, height as i64) * width + reflect_101(x, width as i64)])
    };
    let responses: Vec<f64> = (0..height as i64)
        .flat_map(|y| (0..width as i64).map(move |x| (x, y)))
        .map(|(x, y)| at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) - 4.0 * at(x, y))
        .collect();
    let n = responses.len() as f64;
    let mean = responses.iter().sum::<f64>() / n;
    responses.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n
}

/// Percentile with linear interpolation, like `numpy.percentile`.
fn percentile(sorted: &[u8], p: f64) -> f64 {
    let rank = p / 100.0 * (sorted.len() - 1) as f64;
    let (low, high) = (rank.floor() as usize, rank.ceil() as usize);
    let weight = rank - rank.floor();
    f64::from(sorted[low]) * (1.0 - weight) + f64::from(sorted[high]) * weight
}

pub fn texture_stats(image: &RgbImage, window: Window) -> TextureStats {
    let plane: Vec<u8> = window.pixels(image).map(gray).collect();
    let mut sorted = plane.clone();
    sorted.sort_unstable();
    TextureStats {
        laplacian_variance: laplacian_variance(
            &plane,
            window.width() as usize,
            window.height() as usize,
        ),
        p10: percentile(&sorted, 10.0),
        p90: percentile(&sorted, 90.0),
    }
}

/// Box shape: big enough for a crown and not a thin sliver.
// Ref: Zheng et al. (2023), arXiv:2310.13481 — crown aspect-ratio and minimum size plausibility.
pub fn has_crown_shape(window: Window, min_crown_px: u32) -> bool {
    let (short, long) = (
        window.width().min(window.height()),
        window.width().max(window.height()),
    );
    short >= min_crown_px && f64::from(long) / f64::from(short) <= MAX_CROWN_ASPECT_RATIO
}

/// Colour: not a bright roof, not blue, not a red/orange artificial surface.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      BT.601 luminance (0.299R + 0.587G + 0.114B) and RGB channel dominance reject non-canopy roofs.
pub fn has_canopy_colour(stats: ColourStats) -> bool {
    let [r, g, b] = stats.mean_rgb;
    let brightness = 0.114 * b + 0.587 * g + 0.299 * r;
    let blue_dominant = b > g + BLUE_DOMINANCE_MARGIN && b > r + BLUE_DOMINANCE_MARGIN;
    let red_artificial = r > g + RED_ARTIFICIAL_MARGIN && stats.green_ratio < 0.05;
    brightness <= MAX_CANOPY_BRIGHTNESS && !blue_dominant && !red_artificial
}

/// Texture: crowns have internal shadows and highlights; grass, dirt and
/// cast shadows are flatter. Dry (non-green) crowns must pass stricter checks.
// Ref: Gan et al. (2023), Remote Sensing 15(3), 778 (https://doi.org/10.3390/rs15030778)
//      Canopy texture variance and quantile spread distinguish crowns from flat grass/shadows.
pub fn has_canopy_texture(
    texture: TextureStats,
    core_green: f64,
    short_side_px: u32,
    confidence: f64,
) -> bool {
    let TextureStats {
        laplacian_variance: lap,
        p10,
        p90,
    } = texture;
    let flat_grass =
        confidence < LOW_CONFIDENCE && lap < FLAT_GRASS_MAX_TEXTURE && p10 > FLAT_GRASS_MIN_P10;
    let dry = core_green < DRY_CORE_GREEN_RATIO;
    let weak_dry = dry
        && (confidence < MIN_DRY_CONFIDENCE
            || short_side_px < MIN_DRY_CROWN_PX
            || lap < MIN_DRY_TEXTURE
            || p90 < MIN_DRY_P90
            || (confidence < HIGH_DRY_CONFIDENCE && p10 > MAX_DRY_P10));
    lap >= MIN_CANOPY_TEXTURE && !flat_grass && !weak_dry
}

/// All checks, cheapest first.
pub fn is_plausible_canopy(
    image: &RgbImage,
    candidate: &crate::model::ScoredBox,
    min_crown_px: u32,
) -> bool {
    let Some(window) = Window::of(&candidate.bbox, image.dimensions()) else {
        return false;
    };
    if !has_crown_shape(window, min_crown_px) || !has_canopy_colour(colour_stats(image, window)) {
        return false;
    }
    let texture = texture_stats(image, window);
    let green = core_green_ratio(image, window);
    let short_side = window.width().min(window.height());
    has_canopy_texture(texture, green, short_side, candidate.confidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BBox;
    use image::Rgb;

    fn patch(rgb: [u8; 3]) -> RgbImage {
        RgbImage::from_pixel(20, 20, Rgb(rgb))
    }

    fn whole() -> Window {
        Window {
            x1: 0,
            y1: 0,
            x2: 20,
            y2: 20,
        }
    }

    #[test]
    fn colour_check_keeps_trees_and_rejects_roofs() {
        let colour_ok = |rgb| has_canopy_colour(colour_stats(&patch(rgb), whole()));
        assert!(colour_ok([95, 110, 70]), "green tree");
        assert!(colour_ok([140, 130, 110]), "dry tree");
        assert!(!colour_ok([187, 233, 245]), "bright roof");
        assert!(!colour_ok([90, 110, 160]), "blue roof");
        assert!(!colour_ok([184, 145, 141]), "orange playground");
    }

    #[test]
    fn shape_check_rejects_slivers_and_tiny_boxes() {
        assert!(has_crown_shape(whole(), 10));
        assert!(!has_crown_shape(Window { x2: 5, ..whole() }, 0));
        assert!(!has_crown_shape(whole(), 24));
    }

    #[test]
    fn hsv_matches_opencv() {
        assert_eq!(hsv([0, 255, 0]), (60, 255, 255));
        assert_eq!(hsv([255, 0, 0]), (0, 255, 255));
        assert_eq!(hsv([0, 0, 255]), (120, 255, 255));
        assert_eq!(hsv([255, 0, 255]), (150, 255, 255));
        assert_eq!(hsv([128, 128, 128]), (0, 0, 128));
    }

    #[test]
    fn flat_patch_has_no_texture() {
        let texture = texture_stats(&patch([90, 120, 80]), whole());
        assert_eq!(texture.laplacian_variance, 0.0);
        assert!(!has_canopy_texture(texture, 1.0, 20, 0.9));
    }

    #[test]
    fn checkerboard_has_strong_texture() {
        let board = RgbImage::from_fn(20, 20, |x, y| {
            if (x + y) % 2 == 0 {
                Rgb([40, 90, 30])
            } else {
                Rgb([120, 200, 100])
            }
        });
        let texture = texture_stats(&board, whole());
        assert!(texture.laplacian_variance > MIN_CANOPY_TEXTURE);
        assert!(has_canopy_texture(texture, 1.0, 20, 0.9));
    }

    #[test]
    fn percentile_interpolates_like_numpy() {
        assert_eq!(percentile(&[0, 10, 20, 30, 40], 10.0), 4.0);
        assert_eq!(percentile(&[7], 90.0), 7.0);
    }

    #[test]
    fn green_core_ratio_counts_only_the_center() {
        let image = RgbImage::from_fn(10, 10, |x, y| {
            let in_center = (2..8).contains(&x) && (2..8).contains(&y);
            if in_center {
                Rgb([40, 160, 40])
            } else {
                Rgb([120, 100, 80])
            }
        });
        let box_window = Window {
            x1: 0,
            y1: 0,
            x2: 10,
            y2: 10,
        };
        assert_eq!(core_green_ratio(&image, box_window), 1.0);
    }

    #[test]
    fn boxes_outside_the_image_are_not_canopy() {
        let candidate = crate::model::ScoredBox {
            bbox: BBox {
                x_min: 30.0,
                y_min: 30.0,
                x_max: 40.0,
                y_max: 40.0,
            },
            confidence: 0.9,
        };
        assert!(!is_plausible_canopy(&patch([90, 120, 80]), &candidate, 0));
    }
}
