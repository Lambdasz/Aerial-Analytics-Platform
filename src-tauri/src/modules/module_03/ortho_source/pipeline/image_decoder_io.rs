//! I/O operations for opening and decoding JPEG and PNG image files from disk.
//!
//! Functions:
//! - `detect_jpeg_progressive_and_dimensions`: Reads the first 128 KB of a JPEG file and calls `parse_jpeg_sof_from_bytes`.
//! - `decode_and_scale_jpeg_idct`: Decodes a JPEG with IDCT downscaling and resamples in parallel via Rayon.
//! - `decode_and_scale_png`: Opens a PNG from disk and resamples it (parallel for interlaced, O(1) RAM streaming for non-interlaced).

use std::fs::File;
use std::io::{BufReader, Read};
use std::ops::ControlFlow;
use std::path::Path;

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::MAX_IMAGE_DIMENSION_PX;
use crate::modules::module_03::ortho_source::jpeg_wrapper::decode_jpeg_with_idct_scale;
use crate::modules::module_03::ortho_source::pipeline::image_resampling_logic::{
    expand_grayscale_alpha_to_rgba_parallel, expand_grayscale_to_rgb_parallel,
    parse_jpeg_sof_from_bytes, resample_rgb_buffer_parallel, JpegHeaderProbe,
};
use crate::modules::module_03::ortho_source::streaming_resampler::{
    resample_buffer_parallel, ChannelCount, StreamingResampler,
};

/// Detects whether a JPEG file is progressive (SOF2 marker) and extracts its dimensions.
/// Rejects progressive JPEGs > 40 MP immediately without allocating pixel buffers in RAM.
pub fn detect_jpeg_progressive_and_dimensions(
    path: &Path,
) -> Result<(bool, u32, u32), OrthoImportError> {
    // Technical reason for `let mut file` & `let mut buf`: `std::io::Read::read_to_end` requires `&mut self` & `&mut Vec<u8>`.
    let mut file = File::open(path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to open JPEG file: {}", e)))?;
    let mut buf = Vec::new();
    Read::by_ref(&mut file)
        .take(131072)
        .read_to_end(&mut buf)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to read JPEG header: {}", e)))?;

    match parse_jpeg_sof_from_bytes(&buf)? {
        JpegHeaderProbe::Found {
            is_progressive,
            width,
            height,
        } => Ok((is_progressive, width, height)),
        JpegHeaderProbe::NotFoundInPrefix => {
            let (w, h) = image::image_dimensions(path).map_err(|e| {
                OrthoImportError::FileKorup(format!("Failed to read JPEG image dimensions: {}", e))
            })?;
            Ok((false, w, h))
        }
    }
}

/// Decodes a baseline JPEG with IDCT downscaling to the target limit (4,096 px)
/// and resamples the resulting buffer in parallel using Rayon.
pub fn decode_and_scale_jpeg_idct(
    source_path: &Path,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let decoded = decode_jpeg_with_idct_scale(source_path, target_dim)?;
    resample_rgb_buffer_parallel(decoded.pixels, decoded.width, decoded.height, target_dim)
}

/// Decodes a PNG and checks for an alpha channel.
/// - Non-interlaced PNGs are processed row-by-row via `StreamingResampler` (O(1) RAM < 50 KB).
/// - Interlaced PNGs (Adam7 <= 25 MP) are decoded in full and resampled in parallel using Rayon.
pub fn decode_and_scale_png(
    source_path: &Path,
    target_dim: u32,
) -> Result<(image::DynamicImage, bool), OrthoImportError> {
    let file = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to open PNG file: {}", e)))?;
    let buf_reader = BufReader::new(file);

    // Technical reason for `let mut decoder` & `let mut reader`: the `png` crate requires `&mut self` for configuration & stream decoding.
    let mut decoder = png::Decoder::new(buf_reader);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to read PNG info: {}", e)))?;

    let info = reader.info();
    let (orig_w, orig_h) = (info.width, info.height);
    let (color_type, _bit_depth) = reader.output_color_type();
    let is_interlaced = info.interlaced;

    if color_type != png::ColorType::Rgba
        && color_type != png::ColorType::Rgb
        && color_type != png::ColorType::Grayscale
        && color_type != png::ColorType::GrayscaleAlpha
    {
        return Err(OrthoImportError::FormatTidakDidukung(
            "Unsupported PNG color format.".to_string(),
        ));
    }

    let has_alpha =
        color_type == png::ColorType::Rgba || color_type == png::ColorType::GrayscaleAlpha;

    let total_pixels = orig_w as u64 * orig_h as u64;

    if orig_w > MAX_IMAGE_DIMENSION_PX
        || orig_h > MAX_IMAGE_DIMENSION_PX
        || total_pixels > 144_000_000
    {
        return Err(OrthoImportError::MelebihiBatas {
            width: orig_w,
            height: orig_h,
            max_dimension: MAX_IMAGE_DIMENSION_PX,
            message: format!(
                "PNG dimensions {}x{} exceed the 144 MP safety limit.",
                orig_w, orig_h
            ),
        });
    }

    if is_interlaced && total_pixels > 25_000_000 {
        return Err(OrthoImportError::MelebihiBatas {
            width: orig_w,
            height: orig_h,
            max_dimension: 5000,
            message: format!(
                "Interlaced (Adam7) PNG at {}x{} ({:.1} MP) exceeds the 25 MP safety limit because it requires full-frame memory allocation. Please save as non-interlaced PNG or JPEG.",
                orig_w, orig_h, total_pixels as f64 / 1_000_000.0
            ),
        });
    }

    let channel_count = if has_alpha {
        ChannelCount::Rgba
    } else {
        ChannelCount::Rgb
    };

    let resampled = if is_interlaced {
        // Interlaced (Adam7) <= 25 MP: full frame in memory -> channel expansion + parallel Rayon resampling
        // Technical reason for `let mut buf`: `png::Reader::next_frame(&mut [u8])` writes pixels directly into the destination buffer.
        let mut buf = vec![0; reader.output_buffer_size()];
        let output_info = reader.next_frame(&mut buf).map_err(|e| {
            OrthoImportError::FileKorup(format!("Failed to decode interlaced PNG frame: {}", e))
        })?;
        buf.truncate(output_info.buffer_size());

        let normalized_buf = match color_type {
            png::ColorType::Grayscale => expand_grayscale_to_rgb_parallel(&buf),
            png::ColorType::GrayscaleAlpha => expand_grayscale_alpha_to_rgba_parallel(&buf),
            _ => buf,
        };
        resample_buffer_parallel(&normalized_buf, orig_w, orig_h, target_dim, channel_count)?
    } else {
        // Non-interlaced: stream directly row-by-row via reader.next_row() to maintain O(1) RAM
        // Technical reason for `let mut resampler`: row-by-row streaming `push_row_u8(&mut self)` to maintain O(1) RAM.
        let mut resampler = StreamingResampler::new(orig_w, orig_h, target_dim, channel_count)?;
        let stream_res = std::iter::repeat(()).try_fold(
            0u32,
            |y_in, ()| -> ControlFlow<Result<(), OrthoImportError>, u32> {
                match reader.next_row() {
                    Ok(Some(row)) => {
                        let row_slice = row.data();
                        let push_res = match color_type {
                            png::ColorType::Rgba | png::ColorType::Rgb => {
                                resampler.push_row_u8(y_in, row_slice, None)
                            }
                            png::ColorType::Grayscale => {
                                let rgb_row = expand_grayscale_to_rgb_parallel(row_slice);
                                resampler.push_row_u8(y_in, &rgb_row, None)
                            }
                            png::ColorType::GrayscaleAlpha => {
                                let rgba_row = expand_grayscale_alpha_to_rgba_parallel(row_slice);
                                resampler.push_row_u8(y_in, &rgba_row, None)
                            }
                            _ => Ok(()),
                        };
                        match push_res {
                            Ok(()) => ControlFlow::Continue(y_in + 1),
                            Err(err) => ControlFlow::Break(Err(err)),
                        }
                    }
                    Ok(None) => ControlFlow::Break(Ok(())),
                    Err(e) => ControlFlow::Break(Err(OrthoImportError::FileKorup(format!(
                        "Failed to read PNG row: {}",
                        e
                    )))),
                }
            },
        );
        if let ControlFlow::Break(res) = stream_res {
            res?;
        }
        resampler.finish()?
    };

    if has_alpha {
        let rgba = image::RgbaImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Resampled RGBA buffer size mismatch".to_string())
            })?;
        Ok((image::DynamicImage::ImageRgba8(rgba), true))
    } else {
        let rgb = image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Resampled RGB buffer size mismatch".to_string())
            })?;
        Ok((image::DynamicImage::ImageRgb8(rgb), false))
    }
}
