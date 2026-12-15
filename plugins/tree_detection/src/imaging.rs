//! Image transforms that prepare model input. Each one takes an image and
//! returns a new one; the source is never changed.

use image::imageops::{self, FilterType};
use image::RgbImage;
use rayon::prelude::*;

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      CLAHE 8-bit parameters: clip limit 2.0, 8x8 tile grid, 256 intensity bins (L* in 0..100 scaled by 2.55).
const CLAHE_CLIP_LIMIT: f64 = 2.0;
const CLAHE_GRID: usize = 8;
const HISTOGRAM_BINS: usize = 256;

/// Gentle CLAHE on the LAB lightness channel, to lift hazy or overcast
/// imagery before inference. Colour (a, b) is kept as is.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      CIE L*a*b* lightness CLAHE illumination normalization for UAV RGB canopy imagery.
pub fn enhance_contrast(image: &RgbImage) -> RgbImage {
    let (width, height) = image.dimensions();
    let lab: Vec<[f64; 3]> = image
        .as_raw()
        .par_chunks_exact(3)
        .map(|p| srgb_to_lab([p[0], p[1], p[2]]))
        .collect();
    let lightness: Vec<u8> = lab
        .par_iter()
        .map(|l| (l[0] * 2.55).round().clamp(0.0, 255.0) as u8)
        .collect();
    let equalized = clahe(
        &lightness,
        width as usize,
        height as usize,
        CLAHE_CLIP_LIMIT,
        CLAHE_GRID,
    );
    let pixels: Vec<u8> = lab
        .par_iter()
        .zip(equalized.par_iter())
        .flat_map_iter(|(&[_, a, b], &l)| lab_to_srgb([f64::from(l) / 2.55, a, b]))
        .collect();
    RgbImage::from_raw(width, height, pixels).expect("buffer matches image dimensions")
}

/// Resize by `scale`: area-like averaging when shrinking, linear when growing.
pub fn rescaled(image: &RgbImage, scale: f64) -> RgbImage {
    if scale == 1.0 {
        return image.clone();
    }
    let (width, height) = scaled_size(image.dimensions(), scale);
    imageops::resize(image, width, height, FilterType::Triangle)
}

pub fn scaled_size((width, height): (u32, u32), scale: f64) -> (u32, u32) {
    let side = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// Reject a JPEG that ends before its EOI marker; the decoder otherwise pads truncated scans with grey.
// Ref: ITU-T T.81 / ISO/IEC 10918-1 (JPEG): SOI=0xFFD8, EOI=0xFFD9, SOS=0xFFDA, RST0..7=0xFFD0..0xFFD7, TEM=0xFF01.
pub fn check_jpeg_integrity(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(());
    }
    let truncated = || {
        Err(
            "JPEG data ends before its end-of-image marker; the file is incomplete or damaged"
                .to_string(),
        )
    };
    let mut i = 2;
    loop {
        if bytes.get(i) != Some(&0xFF) {
            return if i >= bytes.len() {
                truncated()
            } else {
                Err(format!(
                    "JPEG marker expected at byte {i}; the file is damaged"
                ))
            };
        }
        while bytes.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i) else {
            return truncated();
        };
        i += 1;
        match marker {
            0xD9 => return Ok(()),
            0x01 | 0xD0..=0xD7 => continue,
            _ => {
                let (Some(&hi), Some(&lo)) = (bytes.get(i), bytes.get(i + 1)) else {
                    return truncated();
                };
                let length = usize::from(u16::from_be_bytes([hi, lo]));
                if length < 2 {
                    return Err(format!("JPEG segment at byte {i} has an invalid length"));
                }
                // Skip segment payloads so an EOI inside an EXIF thumbnail is not mistaken for the real one.
                i += length;
                if i > bytes.len() {
                    return truncated();
                }
                if marker == 0xDA {
                    loop {
                        match (bytes.get(i), bytes.get(i + 1)) {
                            (Some(0xFF), Some(0x00 | 0xD0..=0xD7)) => i += 2,
                            (Some(0xFF), Some(_)) => break,
                            (Some(_), _) => i += 1,
                            (None, _) => return truncated(),
                        }
                    }
                }
            }
        }
    }
}

// --- CIE L*a*b* (D65), the float equivalent of OpenCV's 8-bit RGB<->LAB ---
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      IEC 61966-2-1 sRGB linearization and CIE XYZ (D65) <-> CIE L*a*b* transforms.

// Ref: ISO/CIE 11664-4 (CIE 1976 L*a*b*) & IEC 61966-2-1 (sRGB D65 white point).
const WHITE_D65: [f64; 3] = [0.950_456, 1.0, 1.088_754];

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — inverse sRGB gamma curve.
fn srgb_to_linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — forward sRGB gamma curve.
fn linear_to_srgb(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let encoded = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — CIE L*a*b* transfer function f(t).
fn lab_f(t: f64) -> f64 {
    if t > 0.008_856 {
        t.cbrt()
    } else {
        7.787 * t + 16.0 / 116.0
    }
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — inverse CIE L*a*b* transfer function.
fn lab_f_inv(f: f64) -> f64 {
    let cube = f.powi(3);
    if cube > 0.008_856 {
        cube
    } else {
        (f - 16.0 / 116.0) / 7.787
    }
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — D65 RGB-to-XYZ-to-L*a*b* matrix.
fn srgb_to_lab([r, g, b]: [u8; 3]) -> [f64; 3] {
    let (r, g, b) = (srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let x = (0.412_453 * r + 0.357_580 * g + 0.180_423 * b) / WHITE_D65[0];
    let y = (0.212_671 * r + 0.715_160 * g + 0.072_169 * b) / WHITE_D65[1];
    let z = (0.019_334 * r + 0.119_193 * g + 0.950_227 * b) / WHITE_D65[2];
    let (fx, fy, fz) = (lab_f(x), lab_f(y), lab_f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — D65 L*a*b*-to-XYZ-to-RGB matrix.
fn lab_to_srgb([l, a, b]: [f64; 3]) -> [u8; 3] {
    let fy = (l + 16.0) / 116.0;
    let x = lab_f_inv(fy + a / 500.0) * WHITE_D65[0];
    let y = lab_f_inv(fy) * WHITE_D65[1];
    let z = lab_f_inv(fy - b / 200.0) * WHITE_D65[2];
    [
        linear_to_srgb(3.240_479 * x - 1.537_150 * y - 0.498_535 * z),
        linear_to_srgb(-0.969_256 * x + 1.875_992 * y + 0.041_556 * z),
        linear_to_srgb(0.055_648 * x - 0.204_043 * y + 1.057_311 * z),
    ]
}

// --- CLAHE, following OpenCV's 8-bit implementation ---

/// Mirror an out-of-range index back into `0..n` (OpenCV `BORDER_REFLECT_101`).
fn reflect_101(index: usize, n: usize) -> usize {
    if n == 1 {
        return 0;
    }
    let period = 2 * (n - 1);
    let i = index % period;
    if i < n {
        i
    } else {
        period - i
    }
}

/// Clip a tile histogram, redistribute the excess, and turn it into a lookup table.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      CLAHE histogram clipping, uniform excess redistribution, and CDF equalization LUT.
fn tile_lut(
    mut histogram: [u32; HISTOGRAM_BINS],
    clip: u32,
    tile_area: usize,
) -> [u8; HISTOGRAM_BINS] {
    let excess: u32 = histogram
        .iter()
        .map(|&count| count.saturating_sub(clip))
        .sum();
    histogram
        .iter_mut()
        .for_each(|count| *count = (*count).min(clip));
    let batch = excess / HISTOGRAM_BINS as u32;
    let residual = (excess - batch * HISTOGRAM_BINS as u32) as usize;
    histogram.iter_mut().for_each(|count| *count += batch);
    if let Some(step) = HISTOGRAM_BINS.checked_div(residual) {
        (0..HISTOGRAM_BINS)
            .step_by(step.max(1))
            .take(residual)
            .for_each(|bin| histogram[bin] += 1);
    }

    let scale = (HISTOGRAM_BINS - 1) as f64 / tile_area as f64;
    let mut lut = [0u8; HISTOGRAM_BINS];
    histogram
        .iter()
        .scan(0u32, |cumulative, &count| {
            *cumulative += count;
            Some(*cumulative)
        })
        .zip(lut.iter_mut())
        .for_each(|(cumulative, entry)| {
            *entry = (f64::from(cumulative) * scale).round().min(255.0) as u8
        });
    lut
}

/// Neighbouring tiles and the weight of the second one, for one axis.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — CLAHE tile-center bilinear weights (offset -0.5).
fn tile_weights(position: usize, tile_size: usize, tiles: usize) -> (usize, usize, f64) {
    let t = position as f64 / tile_size as f64 - 0.5;
    let first = t.floor();
    let weight = t - first;
    let lower = first.max(0.0) as usize;
    let upper = ((first + 1.0).max(0.0) as usize).min(tiles - 1);
    (lower, upper, weight)
}

/// Bilinearly interpolate a pixel intensity from its 4 surrounding CLAHE tile LUTs.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 — CLAHE bilinear tile interpolation.
fn interpolate_clahe_pixel(
    value: usize,
    luts: &[[u8; HISTOGRAM_BINS]],
    grid: usize,
    (tx1, tx2, xa): (usize, usize, f64),
    (ty1, ty2, ya): (usize, usize, f64),
) -> u8 {
    let lut = |tx: usize, ty: usize| f64::from(luts[ty * grid + tx][value]);
    let top = lut(tx1, ty1) * (1.0 - xa) + lut(tx2, ty1) * xa;
    let bottom = lut(tx1, ty2) * (1.0 - xa) + lut(tx2, ty2) * xa;
    (top * (1.0 - ya) + bottom * ya).round().clamp(0.0, 255.0) as u8
}

/// Contrast Limited Adaptive Histogram Equalization of an 8-bit plane.
// Ref: Pugh et al. (2024), Frontiers in Plant Science 15, 1339864 (https://doi.org/10.3389/fpls.2024.1339864)
//      8x8 tile-grid CLAHE with clip limit 2.0 and bilinear interpolation across tiles.
pub fn clahe(plane: &[u8], width: usize, height: usize, clip_limit: f64, grid: usize) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let padded = |n: usize| n.div_ceil(grid) * grid;
    let (tile_w, tile_h) = (padded(width) / grid, padded(height) / grid);
    let tile_area = tile_w * tile_h;
    let clip = ((clip_limit * tile_area as f64 / HISTOGRAM_BINS as f64) as u32).max(1);
    let sample = |x: usize, y: usize| plane[reflect_101(y, height) * width + reflect_101(x, width)];

    let luts: Vec<[u8; HISTOGRAM_BINS]> = (0..grid * grid)
        .into_par_iter()
        .map(|tile| {
            let (tx, ty) = (tile % grid, tile / grid);
            let mut histogram = [0u32; HISTOGRAM_BINS];
            for y in ty * tile_h..(ty + 1) * tile_h {
                for x in tx * tile_w..(tx + 1) * tile_w {
                    histogram[usize::from(sample(x, y))] += 1;
                }
            }
            tile_lut(histogram, clip, tile_area)
        })
        .collect();

    let columns: Vec<(usize, usize, f64)> =
        (0..width).map(|x| tile_weights(x, tile_w, grid)).collect();
    (0..height)
        .into_par_iter()
        .flat_map_iter(|y| {
            let y_weights = tile_weights(y, tile_h, grid);
            let luts = &luts;
            let row = &plane[y * width..(y + 1) * width];
            row.iter().zip(columns.iter()).map(move |(&px, &x_w)| {
                interpolate_clahe_pixel(usize::from(px), luts, grid, x_w, y_weights)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_round_trip_keeps_colours() {
        for rgb in [[0, 0, 0], [255, 255, 255], [70, 110, 95], [200, 30, 140]] {
            let back = lab_to_srgb(srgb_to_lab(rgb));
            let close = back.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(close, "{rgb:?} came back as {back:?}");
        }
    }

    #[test]
    fn clahe_leaves_a_flat_plane_flat_and_stretches_a_gradient() {
        let flat = clahe(&[100; 64 * 64], 64, 64, 2.0, 8);
        assert!(flat.windows(2).all(|w| w[0] == w[1]));

        let gradient: Vec<u8> = (0..64 * 64).map(|i| 100 + (i % 64 / 4) as u8).collect();
        let stretched = clahe(&gradient, 64, 64, 2.0, 8);
        let span = |p: &[u8]| p.iter().max().unwrap() - p.iter().min().unwrap();
        assert!(span(&stretched) > span(&gradient));
    }

    #[test]
    fn clahe_handles_sizes_not_divisible_by_the_grid() {
        let plane: Vec<u8> = (0..37 * 23).map(|i| (i * 7 % 256) as u8).collect();
        assert_eq!(clahe(&plane, 37, 23, 2.0, 8).len(), 37 * 23);
    }

    #[test]
    fn reflect_101_mirrors_without_repeating_the_edge() {
        assert_eq!([4, 5, 6].map(|i| reflect_101(i, 5)), [4, 3, 2]);
        assert_eq!(reflect_101(3, 1), 0);
    }

    #[test]
    fn scaled_size_never_reaches_zero() {
        assert_eq!(scaled_size((4000, 3000), 0.1), (400, 300));
        assert_eq!(scaled_size((5, 5), 0.01), (1, 1));
    }

    fn sample_jpeg(width: u32, height: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 3) as u8, 90])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn complete_jpeg_and_non_jpeg_pass_integrity_check() {
        assert!(check_jpeg_integrity(&sample_jpeg(64, 48)).is_ok());
        assert!(check_jpeg_integrity(b"\x89PNG\r\n\x1a\n....").is_ok());
        assert!(check_jpeg_integrity(b"").is_ok());
    }

    #[test]
    fn truncated_jpeg_is_rejected_at_any_cut() {
        let full = sample_jpeg(64, 48);
        for cut in [3, 20, full.len() / 3, full.len() / 2, full.len() - 1] {
            assert!(
                check_jpeg_integrity(&full[..cut]).is_err(),
                "cut at {cut} of {} passed",
                full.len()
            );
        }
    }

    #[test]
    fn eoi_inside_segment_payload_does_not_terminate_jpeg() {
        let data = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD9, 0x00, 0x00];
        assert!(check_jpeg_integrity(&data).is_err());
    }

    #[test]
    fn trailing_bytes_after_eoi_are_allowed() {
        let mut data = sample_jpeg(16, 16);
        data.extend_from_slice(&[0u8; 32]);
        assert!(check_jpeg_integrity(&data).is_ok());
    }
}
