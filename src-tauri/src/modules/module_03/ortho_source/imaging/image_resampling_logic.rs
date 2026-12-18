//! Pure pixel resampling logic and JPEG header parsing from memory buffers (zero I/O).
//!
//! Note on Rust built-ins: leverages slice operations (`chunks_exact`, `len`), iterators
//! (`map`, `zip`, `collect`), and `Ord::max` (`u32::max`) for target dimension scaling.
//!
//! Components and functions defined in this file:
//! - `parse_jpeg_sof_from_bytes`: Parses JPEG SOF markers (Baseline/Progressive/Arithmetic/12-bit/CMYK) from a header buffer.
//! - `expand_grayscale_to_rgb_parallel`: Converts a grayscale row/frame to RGB in parallel via Rayon.
//! - `expand_grayscale_alpha_to_rgba_parallel`: Converts a grayscale+alpha row/frame to RGBA in parallel via Rayon.
//! - `resample_rgb_buffer_parallel`: Resamples a raw RGB buffer in parallel per output row using Rayon.
//! - `resample_dynamic_image_box_filter`: Box-filter resamples a `DynamicImage` in parallel via Rayon.
//! - `resample_rgb_image_box_filter`: Box-filter resamples an `RgbImage` in parallel via Rayon.

use std::ops::ControlFlow;

use rayon::prelude::*;

use super::streaming_resampler_logic::{resample_buffer_parallel, ChannelCount};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::ortho_constants::MAX_PROGRESSIVE_JPEG_PIXELS;

// ── JPEG Marker Constants (ITU-T Rec. T.81 | ISO/IEC 10918-1:1993, Annex B, Table B.1, p. 32) ─
// Reference:
// - CCITT / ITU-T Rec. T.81 | ISO/IEC 10918-1 (1992), Annex B, Table B.1 (p. 32) & Clause B.2.2 /
//   Table B.2 (pp. 35–36).
// - Wallace, G. K. (1991). "The JPEG Still Picture Compression Standard", CACM 34(4), 30–44.

/// Leading prefix byte of every two-byte JPEG marker (`0xFF`).
const JPEG_MARKER_PREFIX: u8 = 0xFF;
/// Byte-stuffing escape (`0xFF 0x00`) inside entropy-coded data — not a marker.
const JPEG_STUFFED_ZERO: u8 = 0x00;

/// First standalone restart marker (`RST0*`, `X'FFD0'`).
/// Markers `RST0..=RST7` (`0xD0..=0xD7`), `SOI*` (`0xD8`), and `EOI*` (`0xD9`) are stand-alone
/// markers in ITU-T T.81 Table B.1: they carry no 2-byte segment length field, so the scanner
/// advances by exactly 2 bytes (`i + 2`).
const JPEG_MARKER_RST0: u8 = 0xD0;
/// Start of Image (`SOI*`, `X'FFD8'`).
const JPEG_MARKER_SOI: u8 = 0xD8;
/// End of Image (`EOI*`, `X'FFD9'`).
const JPEG_MARKER_EOI: u8 = 0xD9;

/// Start of Frame, Baseline DCT, Huffman (`SOF0`, `X'FFC0'`).
const JPEG_MARKER_SOF0_BASELINE: u8 = 0xC0;
/// Start of Frame, Progressive DCT, Huffman (`SOF2`, `X'FFC2'`).
const JPEG_MARKER_SOF2_PROGRESSIVE: u8 = 0xC2;
/// Define Huffman Table (`DHT`, `X'FFC4'`) — lies inside `0xC0..=0xC7` but is NOT a frame header.
const JPEG_MARKER_DHT: u8 = 0xC4;
/// Upper bound of Huffman-coded Start of Frame markers (`SOF7`, `X'FFC7'`).
const JPEG_MARKER_SOF7_HUFFMAN_END: u8 = 0xC7;
/// Arithmetic-coded Start of Frame markers (`SOF9`–`SOF11`: `0xC9..=0xCB`; `SOF13`–`SOF15`: `0xCD..=0xCF`).
/// (`0xCC` is `DAC`, Define Arithmetic Coding conditioning.)
const JPEG_MARKER_SOF9_ARITH: u8 = 0xC9;
const JPEG_MARKER_SOF11_ARITH: u8 = 0xCB;
const JPEG_MARKER_SOF13_ARITH: u8 = 0xCD;
const JPEG_MARKER_SOF15_ARITH: u8 = 0xCF;

/// Frame header byte offsets relative to marker prefix `i` (ITU-T T.81 Clause B.2.2 & Table B.2, pp. 35–36):
/// `i..i+2`: marker, `i+2..i+4`: `Lf` (16-bit length), `i+4`: `P` (8-bit precision),
/// `i+5..i+7`: `Y` (16-bit height), `i+7..i+9`: `X` (16-bit width), `i+9`: `Nf` (8-bit components).
const SOF_OFFSET_PRECISION: usize = 4;
const SOF_OFFSET_HEIGHT_HI: usize = 5;
const SOF_OFFSET_HEIGHT_LO: usize = 6;
const SOF_OFFSET_WIDTH_HI: usize = 7;
const SOF_OFFSET_WIDTH_LO: usize = 8;
const SOF_OFFSET_COMPONENTS: usize = 9;

/// Result of inspecting SOF markers from a JPEG header buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegHeaderProbe {
    /// SOF marker found (`(is_progressive, width, height)`).
    Found {
        /// Whether the JPEG is progressive.
        is_progressive: bool,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Initial 128 KB buffer did not contain an SOF marker (requires dimension fallback).
    NotFoundInPrefix,
}

/// Pure: Validates JPEG SOF coding, sample precision (`P`, 8-bit only), and component count
/// (`Nf`, rejecting 4-component CMYK/YCCK) per ITU-T Rec. T.81 Table B.1 & Table B.2 (pp. 32, 36).
fn validate_jpeg_sof_marker(marker: u8, buf: &[u8], i: usize) -> Result<(), OrthoImportError> {
    if matches!(
        marker,
        JPEG_MARKER_SOF9_ARITH..=JPEG_MARKER_SOF11_ARITH
            | JPEG_MARKER_SOF13_ARITH..=JPEG_MARKER_SOF15_ARITH
    ) {
        return Err(OrthoImportError::FormatTidakDidukung(
            "Arithmetic-coded JPEG (SOF9/SOF10) is not supported. Please save the image using standard Huffman coding."
                .to_string(),
        ));
    }
    let is_huffman_sof = (JPEG_MARKER_SOF0_BASELINE..=JPEG_MARKER_SOF7_HUFFMAN_END)
        .contains(&marker)
        && marker != JPEG_MARKER_DHT;
    if !is_huffman_sof || i + SOF_OFFSET_COMPONENTS >= buf.len() {
        return Ok(());
    }
    if buf[i + SOF_OFFSET_PRECISION] == 12 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "12-bit JPEG is not supported. Only 8-bit JPEG is supported.".to_string(),
        ));
    }
    if buf[i + SOF_OFFSET_COMPONENTS] == 4 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "4-component JPEG (CMYK/YCCK) is not supported. Please convert the image to RGB color space."
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure: Extracts `(is_progressive, width, height)` from `SOF0`/`SOF1`/`SOF2` frame headers
/// (`Y` at `i+5..i+7`, `X` at `i+7..i+9` per ITU-T Rec. T.81 Table B.2, p. 36).
fn probe_sof_dimensions(
    marker: u8,
    buf: &[u8],
    i: usize,
) -> Result<Option<JpegHeaderProbe>, OrthoImportError> {
    if !matches!(
        marker,
        JPEG_MARKER_SOF0_BASELINE..=JPEG_MARKER_SOF2_PROGRESSIVE
    ) {
        return Ok(None);
    }
    let height =
        ((buf[i + SOF_OFFSET_HEIGHT_HI] as u32) << 8) | (buf[i + SOF_OFFSET_HEIGHT_LO] as u32);
    let width =
        ((buf[i + SOF_OFFSET_WIDTH_HI] as u32) << 8) | (buf[i + SOF_OFFSET_WIDTH_LO] as u32);
    let is_progressive = marker == JPEG_MARKER_SOF2_PROGRESSIVE;

    if is_progressive {
        let total_pixels = width as u64 * height as u64;
        if total_pixels > MAX_PROGRESSIVE_JPEG_PIXELS {
            return Err(OrthoImportError::MelebihiBatas {
                width,
                height,
                max_dimension: 6324,
                message: format!(
                    "Progressive JPEG at {}x{} ({:.1} MP) exceeds the 40 MP safety limit. Please save the image as baseline JPEG or PNG.",
                    width,
                    height,
                    total_pixels as f64 / 1_000_000.0
                ),
            });
        }
    }
    Ok(Some(JpegHeaderProbe::Found {
        is_progressive,
        width,
        height,
    }))
}

/// Pure: Advances one marker step while scanning a JPEG byte slice for an SOF marker.
fn scan_jpeg_marker_step(
    buf: &[u8],
    i: usize,
) -> ControlFlow<Result<JpegHeaderProbe, OrthoImportError>, usize> {
    if i + SOF_OFFSET_WIDTH_LO >= buf.len() {
        return ControlFlow::Break(Ok(JpegHeaderProbe::NotFoundInPrefix));
    }
    if buf[i] != JPEG_MARKER_PREFIX {
        return ControlFlow::Continue(i + 1);
    }
    let marker = buf[i + 1];
    if marker == JPEG_MARKER_PREFIX || marker == JPEG_STUFFED_ZERO {
        return ControlFlow::Continue(i + 1);
    }
    // Stand-alone markers (RST0..=RST7, SOI, EOI) have no 2-byte length field (ITU-T T.81 Table B.1).
    if (JPEG_MARKER_RST0..=JPEG_MARKER_EOI).contains(&marker) {
        return ControlFlow::Continue(i + 2);
    }
    if let Err(err) = validate_jpeg_sof_marker(marker, buf, i) {
        return ControlFlow::Break(Err(err));
    }
    match probe_sof_dimensions(marker, buf, i) {
        Ok(Some(probe)) => return ControlFlow::Break(Ok(probe)),
        Err(err) => return ControlFlow::Break(Err(err)),
        Ok(None) => {}
    }
    let segment_len = ((buf[i + 2] as usize) << 8) | (buf[i + 3] as usize);
    ControlFlow::Continue(i + 2 + segment_len)
}

/// Purely parses JPEG SOF header markers from a byte slice (`&[u8]`) with no disk access,
/// following ITU-T Rec. T.81 | ISO/IEC 10918-1 (1992), Annex B, Table B.1 & Clause B.2.2.
pub fn parse_jpeg_sof_from_bytes(buf: &[u8]) -> Result<JpegHeaderProbe, OrthoImportError> {
    if buf.len() < 4 || buf[0] != JPEG_MARKER_PREFIX || buf[1] != JPEG_MARKER_SOI {
        return Err(OrthoImportError::FormatTidakDidukung(
            "File is not a valid JPEG file".to_string(),
        ));
    }

    match std::iter::repeat(()).try_fold(2usize, |i, ()| scan_jpeg_marker_step(buf, i)) {
        ControlFlow::Break(res) => res,
        ControlFlow::Continue(_) => Ok(JpegHeaderProbe::NotFoundInPrefix),
    }
}

/// Converts an 8-bit grayscale buffer to 3-channel RGB in parallel using Rayon.
pub fn expand_grayscale_to_rgb_parallel(gray: &[u8]) -> Vec<u8> {
    // Technical reason for `let mut rgb`: Rayon `par_chunks_exact_mut` requires a mutable in-place parallel output buffer.
    let mut rgb = vec![0u8; gray.len() * 3];
    rgb.par_chunks_exact_mut(3)
        .zip(gray.par_iter())
        .for_each(|(dst, &g)| {
            dst[0] = g;
            dst[1] = g;
            dst[2] = g;
        });
    rgb
}

/// Converts an 8-bit grayscale+alpha buffer to 4-channel RGBA in parallel using Rayon.
pub fn expand_grayscale_alpha_to_rgba_parallel(gray_alpha: &[u8]) -> Vec<u8> {
    let px_count = gray_alpha.len() / 2;
    // Technical reason for `let mut rgba`: Rayon `par_chunks_exact_mut` requires a mutable in-place parallel output buffer.
    let mut rgba = vec![0u8; px_count * 4];
    rgba.par_chunks_exact_mut(4)
        .zip(gray_alpha.par_chunks_exact(2))
        .for_each(|(dst, src)| {
            dst[0] = src[0];
            dst[1] = src[0];
            dst[2] = src[0];
            dst[3] = src[1];
        });
    rgba
}

/// Resamples a raw RGB pixel buffer to the `target_dim` limit in parallel with Rayon (`par_chunks_mut`).
pub fn resample_rgb_buffer_parallel(
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let cur_longest = width.max(height);
    if cur_longest > target_dim && target_dim > 0 {
        let resampled =
            resample_buffer_parallel(&pixels, width, height, target_dim, ChannelCount::Rgb)?;
        image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data).ok_or_else(
            || OrthoImportError::InternalError("Resampled JPEG buffer size mismatch".to_string()),
        )
    } else {
        image::RgbImage::from_raw(width, height, pixels).ok_or_else(|| {
            OrthoImportError::InternalError("JPEG pixel buffer size mismatch".to_string())
        })
    }
}

/// Resamples a `DynamicImage` to the target limit in parallel per output row with Rayon.
pub fn resample_dynamic_image_box_filter(
    image: &image::DynamicImage,
    target_dim: u32,
) -> Result<image::DynamicImage, OrthoImportError> {
    let (orig_w, orig_h) = (image.width(), image.height());
    let longest = orig_w.max(orig_h);
    if longest <= target_dim || target_dim == 0 {
        return Ok(image.clone());
    }

    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        let resampled = resample_buffer_parallel(
            rgba.as_raw(),
            orig_w,
            orig_h,
            target_dim,
            ChannelCount::Rgba,
        )?;
        let out_img = image::RgbaImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Failed to build resampled RGBA buffer".to_string())
            })?;
        Ok(image::DynamicImage::ImageRgba8(out_img))
    } else {
        let rgb = image.to_rgb8();
        let resampled =
            resample_buffer_parallel(rgb.as_raw(), orig_w, orig_h, target_dim, ChannelCount::Rgb)?;
        let out_img = image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Failed to build resampled RGB buffer".to_string())
            })?;
        Ok(image::DynamicImage::ImageRgb8(out_img))
    }
}

/// Resamples an `RgbImage` to the target limit in parallel per output row with Rayon.
pub fn resample_rgb_image_box_filter(
    rgb: &image::RgbImage,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let (orig_w, orig_h) = (rgb.width(), rgb.height());
    let longest = orig_w.max(orig_h);
    if longest <= target_dim || target_dim == 0 {
        return Ok(rgb.clone());
    }

    let resampled =
        resample_buffer_parallel(rgb.as_raw(), orig_w, orig_h, target_dim, ChannelCount::Rgb)?;
    image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data).ok_or_else(|| {
        OrthoImportError::InternalError("Failed to build resampled RGB buffer".to_string())
    })
}
