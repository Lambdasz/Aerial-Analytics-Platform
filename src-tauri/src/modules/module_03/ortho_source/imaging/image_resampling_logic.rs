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

/// Result of inspecting SOF markers from a JPEG header buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegHeaderProbe {
    /// SOF marker found (`(is_progressive, width, height)`).
    Found {
        is_progressive: bool,
        width: u32,
        height: u32,
    },
    /// Initial 128 KB buffer did not contain an SOF marker (requires dimension fallback).
    NotFoundInPrefix,
}

/// Pure: Validates JPEG SOF coding, precision (8-bit), and channel count (non-CMYK).
fn validate_jpeg_sof_marker(marker: u8, buf: &[u8], i: usize) -> Result<(), OrthoImportError> {
    if matches!(marker, 0xC9..=0xCB | 0xCD..=0xCF) {
        return Err(OrthoImportError::FormatTidakDidukung(
            "Arithmetic-coded JPEG (SOF9/SOF10) is not supported. Please save the image using standard Huffman coding."
                .to_string(),
        ));
    }
    if !(0xC0..=0xC7).contains(&marker) || marker == 0xC4 || i + 9 >= buf.len() {
        return Ok(());
    }
    if buf[i + 4] == 12 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "12-bit JPEG is not supported. Only 8-bit JPEG is supported.".to_string(),
        ));
    }
    if buf[i + 9] == 4 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "4-component JPEG (CMYK/YCCK) is not supported. Please convert the image to RGB color space."
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure: Extracts `(is_progressive, width, height)` for SOF0/SOF1/SOF2 markers.
fn probe_sof_dimensions(
    marker: u8,
    buf: &[u8],
    i: usize,
) -> Result<Option<JpegHeaderProbe>, OrthoImportError> {
    if !matches!(marker, 0xC0..=0xC2) {
        return Ok(None);
    }
    let height = ((buf[i + 5] as u32) << 8) | (buf[i + 6] as u32);
    let width = ((buf[i + 7] as u32) << 8) | (buf[i + 8] as u32);
    let is_progressive = marker == 0xC2;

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
    if i + 8 >= buf.len() {
        return ControlFlow::Break(Ok(JpegHeaderProbe::NotFoundInPrefix));
    }
    if buf[i] != 0xFF {
        return ControlFlow::Continue(i + 1);
    }
    let marker = buf[i + 1];
    if marker == 0xFF || marker == 0x00 {
        return ControlFlow::Continue(i + 1);
    }
    if (0xD0..=0xD9).contains(&marker) {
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

/// Purely parses JPEG SOF header markers from a byte slice (`&[u8]`) with no disk access.
pub fn parse_jpeg_sof_from_bytes(buf: &[u8]) -> Result<JpegHeaderProbe, OrthoImportError> {
    if buf.len() < 4 || buf[0] != 0xFF || buf[1] != 0xD8 {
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
