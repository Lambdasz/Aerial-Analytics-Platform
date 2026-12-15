//! I/O operations for opening and decoding JPEG and PNG image files from disk.

use std::fs::File;
use std::io::{BufReader, Read};
use std::ops::ControlFlow;
use std::path::Path;

use super::jpeg_decoder_wrapper_io::decode_jpeg_with_idct_scale;
use super::raster_import_struct::{SupportedPngColor, ValidatedPngInfo};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::imaging::image_resampling_logic::{
    expand_grayscale_alpha_to_rgba_parallel, expand_grayscale_to_rgb_parallel,
    parse_jpeg_sof_from_bytes, resample_rgb_buffer_parallel, JpegHeaderProbe,
};
use crate::modules::module_03::ortho_source::imaging::resampler_struct::ResampledImage;
use crate::modules::module_03::ortho_source::imaging::streaming_resampler_logic::{
    resample_buffer_parallel, ChannelCount, StreamingResampler,
};
use crate::modules::module_03::ortho_source::ortho_constants::MAX_IMAGE_DIMENSION_PX;

/// Detects whether a JPEG file is progressive (SOF2 marker) and extracts its dimensions.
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

/// Decodes a baseline JPEG with IDCT downscaling to `target_dim` and resamples via Rayon.
pub fn decode_and_scale_jpeg_idct(
    source_path: &Path,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let decoded = decode_jpeg_with_idct_scale(source_path, target_dim)?;
    resample_rgb_buffer_parallel(decoded.pixels, decoded.width, decoded.height, target_dim)
}

/// Pure: Validates PNG color type, 144 MP ceiling, and Adam7 25 MP interlaced safety limit.
fn validate_png_header(
    orig_w: u32,
    orig_h: u32,
    color_type: png::ColorType,
    is_interlaced: bool,
) -> Result<ValidatedPngInfo, OrthoImportError> {
    let color = match color_type {
        png::ColorType::Rgb => SupportedPngColor::Rgb,
        png::ColorType::Rgba => SupportedPngColor::Rgba,
        png::ColorType::Grayscale => SupportedPngColor::Grayscale,
        png::ColorType::GrayscaleAlpha => SupportedPngColor::GrayscaleAlpha,
        _ => {
            return Err(OrthoImportError::FormatTidakDidukung(
                "Unsupported PNG color format.".to_string(),
            ));
        }
    };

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

    Ok(ValidatedPngInfo {
        orig_w,
        orig_h,
        color,
        is_interlaced,
    })
}

/// Decodes an interlaced (Adam7 <= 25 MP) PNG into a full frame and resamples via Rayon.
fn decode_interlaced_png<R: Read>(
    reader: &mut png::Reader<R>,
    info: &ValidatedPngInfo,
    target_dim: u32,
    channel_count: ChannelCount,
) -> Result<ResampledImage, OrthoImportError> {
    // Technical reason for `let mut buf`: `png::Reader::next_frame(&mut [u8])` writes pixels directly into the buffer.
    let mut buf = vec![0; reader.output_buffer_size()];
    let output_info = reader.next_frame(&mut buf).map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to decode interlaced PNG frame: {}", e))
    })?;
    buf.truncate(output_info.buffer_size());

    let normalized_buf = match info.color {
        SupportedPngColor::Rgb | SupportedPngColor::Rgba => buf,
        SupportedPngColor::Grayscale => expand_grayscale_to_rgb_parallel(&buf),
        SupportedPngColor::GrayscaleAlpha => expand_grayscale_alpha_to_rgba_parallel(&buf),
    };
    resample_buffer_parallel(
        &normalized_buf,
        info.orig_w,
        info.orig_h,
        target_dim,
        channel_count,
    )
}

/// Pushes one PNG row into `resampler`, expanding grayscale formats on the fly.
fn push_png_row_to_resampler(
    resampler: &mut StreamingResampler,
    y_in: u32,
    row_slice: &[u8],
    color: SupportedPngColor,
) -> Result<(), OrthoImportError> {
    match color {
        SupportedPngColor::Rgb | SupportedPngColor::Rgba => {
            resampler.push_row_u8(y_in, row_slice, None)
        }
        SupportedPngColor::Grayscale => {
            let rgb_row = expand_grayscale_to_rgb_parallel(row_slice);
            resampler.push_row_u8(y_in, &rgb_row, None)
        }
        SupportedPngColor::GrayscaleAlpha => {
            let rgba_row = expand_grayscale_alpha_to_rgba_parallel(row_slice);
            resampler.push_row_u8(y_in, &rgba_row, None)
        }
    }
}

/// Streams a non-interlaced PNG row-by-row through `StreamingResampler` in O(1) RAM.
fn decode_streaming_png<R: Read>(
    reader: &mut png::Reader<R>,
    info: &ValidatedPngInfo,
    target_dim: u32,
    channel_count: ChannelCount,
) -> Result<ResampledImage, OrthoImportError> {
    // Technical reason for `let mut resampler`: row-by-row streaming `push_row_u8(&mut self)` maintains O(1) RAM.
    let mut resampler =
        StreamingResampler::new(info.orig_w, info.orig_h, target_dim, channel_count)?;

    let stream_res = std::iter::repeat(()).try_fold(0u32, |y_in, ()| match reader.next_row() {
        Ok(Some(row)) => {
            match push_png_row_to_resampler(&mut resampler, y_in, row.data(), info.color) {
                Ok(()) => ControlFlow::Continue(y_in + 1),
                Err(err) => ControlFlow::Break(Err(err)),
            }
        }
        Ok(None) => ControlFlow::Break(Ok(())),
        Err(e) => ControlFlow::Break(Err(OrthoImportError::FileKorup(format!(
            "Failed to read PNG row: {}",
            e
        )))),
    });
    if let ControlFlow::Break(res) = stream_res {
        res?;
    }
    resampler.finish()
}

/// Pure: Wraps a `ResampledImage` into `DynamicImage::ImageRgba8` or `ImageRgb8`.
fn resampled_to_dynamic_image(
    resampled: ResampledImage,
    has_alpha: bool,
) -> Result<(image::DynamicImage, bool), OrthoImportError> {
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

/// Decodes a PNG and checks for an alpha channel.
pub fn decode_and_scale_png(
    source_path: &Path,
    target_dim: u32,
) -> Result<(image::DynamicImage, bool), OrthoImportError> {
    let file = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to open PNG file: {}", e)))?;
    // Technical reason for `let mut decoder` & `let mut reader`: the `png` crate requires `&mut self` for stream decoding.
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to read PNG info: {}", e)))?;

    let (orig_w, orig_h, is_interlaced) = {
        let info = reader.info();
        (info.width, info.height, info.interlaced)
    };
    let (color_type, _) = reader.output_color_type();
    let validated = validate_png_header(orig_w, orig_h, color_type, is_interlaced)?;

    let has_alpha = validated.color.has_alpha();
    let channel_count = if has_alpha {
        ChannelCount::Rgba
    } else {
        ChannelCount::Rgb
    };
    let resampled = if validated.is_interlaced {
        decode_interlaced_png(&mut reader, &validated, target_dim, channel_count)?
    } else {
        decode_streaming_png(&mut reader, &validated, target_dim, channel_count)?
    };
    resampled_to_dynamic_image(resampled, has_alpha)
}
