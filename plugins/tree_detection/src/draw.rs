//! Raster drawing primitives for the overlay. Each one paints onto a canvas the
//! caller owns; coordinates outside the canvas are clipped.

use font8x8::{UnicodeFonts, BASIC_FONTS};
use image::{Rgb, RgbImage};
use rayon::prelude::*;

const GLYPH_PX: i64 = 8;

/// Fill `[x0, x1) x [y0, y1)`.
pub fn fill_rect(
    canvas: &mut RgbImage,
    (x0, y0): (i64, i64),
    (x1, y1): (i64, i64),
    color: Rgb<u8>,
) {
    let (w, h) = (i64::from(canvas.width()), i64::from(canvas.height()));
    for y in y0.clamp(0, h)..y1.clamp(0, h) {
        for x in x0.clamp(0, w)..x1.clamp(0, w) {
            canvas.put_pixel(x as u32, y as u32, color);
        }
    }
}

/// Rectangle outline `thickness` px wide, centered on the box edges.
pub fn stroke_rect(
    canvas: &mut RgbImage,
    (x0, y0): (i64, i64),
    (x1, y1): (i64, i64),
    thickness: i64,
    color: Rgb<u8>,
) {
    let (inner, outer) = (thickness / 2, thickness - thickness / 2);
    fill_rect(
        canvas,
        (x0 - inner, y0 - inner),
        (x1 + outer, y0 + outer),
        color,
    );
    fill_rect(
        canvas,
        (x0 - inner, y1 - inner),
        (x1 + outer, y1 + outer),
        color,
    );
    fill_rect(
        canvas,
        (x0 - inner, y0 - inner),
        (x0 + outer, y1 + outer),
        color,
    );
    fill_rect(
        canvas,
        (x1 - inner, y0 - inner),
        (x1 + outer, y1 + outer),
        color,
    );
}

pub fn fill_circle(canvas: &mut RgbImage, (cx, cy): (i64, i64), radius: i64, color: Rgb<u8>) {
    for dy in -radius..=radius {
        let half = ((radius * radius - dy * dy) as f64).sqrt() as i64;
        fill_rect(
            canvas,
            (cx - half, cy + dy),
            (cx + half + 1, cy + dy + 1),
            color,
        );
    }
}

/// Line of the given thickness: a square brush stamped along Bresenham's path.
pub fn thick_line(
    canvas: &mut RgbImage,
    (x0, y0): (i64, i64),
    (x1, y1): (i64, i64),
    thickness: i64,
    color: Rgb<u8>,
) {
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = ((x1 - x0).signum(), (y1 - y0).signum());
    let (inner, outer) = (thickness / 2, thickness - thickness / 2);
    let (mut x, mut y, mut error) = (x0, y0, dx + dy);
    loop {
        fill_rect(
            canvas,
            (x - inner, y - inner),
            (x + outer, y + outer),
            color,
        );
        if x == x1 && y == y1 {
            break;
        }
        let doubled = 2 * error;
        if doubled >= dy {
            error += dy;
            x += sx;
        }
        if doubled <= dx {
            error += dx;
            y += sy;
        }
    }
}

/// Pixel size of `text` drawn with [`draw_text`] at `scale`.
pub fn text_size(text: &str, scale: i64) -> (i64, i64) {
    (
        text.chars().count() as i64 * GLYPH_PX * scale,
        GLYPH_PX * scale,
    )
}

/// 8x8 bitmap text with its top-left corner at `origin`, each font pixel `scale` px wide.
pub fn draw_text(
    canvas: &mut RgbImage,
    (x, y): (i64, i64),
    text: &str,
    scale: i64,
    color: Rgb<u8>,
) {
    for (index, glyph) in text
        .chars()
        .map(|c| BASIC_FONTS.get(c).unwrap_or([0; 8]))
        .enumerate()
    {
        let left = x + index as i64 * GLYPH_PX * scale;
        for (row, bits) in glyph.iter().enumerate() {
            // Bit 0 is the leftmost font pixel.
            for column in (0..GLYPH_PX).filter(|column| (bits >> column) & 1 == 1) {
                let top_left = (left + column * scale, y + row as i64 * scale);
                fill_rect(
                    canvas,
                    top_left,
                    (top_left.0 + scale, top_left.1 + scale),
                    color,
                );
            }
        }
    }
}

/// `alpha * overlay + (1 - alpha) * base`, per channel.
pub fn blend(base: &RgbImage, overlay: &RgbImage, alpha: f64) -> RgbImage {
    let pixels: Vec<u8> = base
        .as_raw()
        .par_iter()
        .zip(overlay.as_raw().par_iter())
        .map(|(&b, &o)| (alpha * f64::from(o) + (1.0 - alpha) * f64::from(b)).round() as u8)
        .collect();
    RgbImage::from_raw(base.width(), base.height(), pixels)
        .expect("blended buffer matches base dimensions")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb<u8> = Rgb([255, 0, 0]);

    #[test]
    fn drawing_is_clipped_to_the_canvas() {
        let mut canvas = RgbImage::new(10, 10);
        fill_rect(&mut canvas, (-5, -5), (3, 3), RED);
        thick_line(&mut canvas, (-20, 5), (30, 5), 3, RED);
        fill_circle(&mut canvas, (9, 9), 4, RED);
        assert_eq!(*canvas.get_pixel(0, 0), RED);
        assert_eq!(*canvas.get_pixel(9, 5), RED);
        assert_eq!(*canvas.get_pixel(5, 0), Rgb([0, 0, 0]));
    }

    #[test]
    fn stroke_leaves_the_inside_empty() {
        let mut canvas = RgbImage::new(20, 20);
        stroke_rect(&mut canvas, (2, 2), (17, 17), 2, RED);
        assert_eq!(*canvas.get_pixel(2, 10), RED);
        assert_eq!(*canvas.get_pixel(10, 10), Rgb([0, 0, 0]));
    }

    #[test]
    fn text_is_drawn_inside_its_measured_size() {
        let mut canvas = RgbImage::new(40, 20);
        draw_text(&mut canvas, (0, 0), "0.85", 1, RED);
        let (w, h) = text_size("0.85", 1);
        let painted = canvas
            .enumerate_pixels()
            .filter(|(_, _, p)| **p == RED)
            .collect::<Vec<_>>();
        assert!(!painted.is_empty());
        assert!(painted
            .iter()
            .all(|(x, y, _)| i64::from(*x) < w && i64::from(*y) < h));
    }

    #[test]
    fn blend_mixes_channels() {
        let base = RgbImage::from_pixel(1, 1, Rgb([0, 100, 200]));
        let overlay = RgbImage::from_pixel(1, 1, Rgb([100, 100, 0]));
        assert_eq!(
            blend(&base, &overlay, 0.5).get_pixel(0, 0).0,
            [50, 100, 100]
        );
    }
}
