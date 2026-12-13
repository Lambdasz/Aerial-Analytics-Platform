//! Adaptive compression logic and display file writing (JPEG & banded PNG).
//!
//! Structures & Functions:
//! - `AdaptiveEncodeResult`: Struct holding display encoding result metadata (path, size, dimensions, format, warnings).
//! - `CancellableWriter`: I/O writer wrapper that checks `CancellationToken` on every write block.
//! - `encode_display_adaptive`: Adaptive display compression dispatcher based on image format type.
//! - `encode_display_jpeg_adaptive`: Multi-pass JPEG adaptive loop (quality reduction followed by resolution ladder).
//! - `encode_display_png_alpha_adaptive`: Multi-pass PNG adaptive loop with alpha transparency.
//! - `encode_single_jpeg_pass`: Executes a single JPEG file write pass at a given quality ratio.
//! - `encode_single_png_pass`: Executes a single PNG file write pass at a target dimension.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;

pub use super::adaptive_encoder_struct::{
    AdaptiveEncodeResult, CancellableWriter, PngEncodeSettings,
};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::{
    DISPLAY_MAX_BYTES_JPEG, DISPLAY_MAX_BYTES_PNG_ALPHA, DISPLAY_MIN_DIMENSION_PX,
    DISPLAY_TARGET_DIMENSION_PX, PNG_DIMENSION_LADDER,
};
use crate::modules::module_03::ortho_source::job_manager::CancellationToken;
use crate::modules::module_03::ortho_source::pipeline::image_resampling_logic::{
    resample_dynamic_image_box_filter, resample_rgb_image_box_filter,
};

/// Display file size limit in bytes (MiB, base 1024): 5 MiB for JPEG, 10 MiB for PNG with alpha.
fn display_limit_bytes(has_alpha: bool) -> u64 {
    if has_alpha {
        DISPLAY_MAX_BYTES_PNG_ALPHA
    } else {
        DISPLAY_MAX_BYTES_JPEG
    }
}

/// Starting rung: the largest ladder dimension not exceeding the source's longest side;
/// if the source is smaller than the floor, return the floor (1,024 px).
fn png_initial_dimension(max_orig_dim: u32) -> u32 {
    PNG_DIMENSION_LADDER
        .iter()
        .copied()
        .find(|&d| d <= max_orig_dim)
        .unwrap_or(DISPLAY_MIN_DIMENSION_PX)
}

/// Next rung after an encode of size `size` at dimension `cur_dim`.
/// Uses a quadratic estimate (size ~ dimension^2) with a 5% margin, jumping to the nearest rung
/// expected to fit; drops by at least one rung; never goes below the 1,024 px floor.
fn png_next_dimension(cur_dim: u32, size: u64, limit_bytes: u64) -> u32 {
    if cur_dim <= DISPLAY_MIN_DIMENSION_PX {
        return DISPLAY_MIN_DIMENSION_PX;
    }
    let ratio = (limit_bytes as f64 * 0.95 / size.max(1) as f64).sqrt();
    let est_dim = (cur_dim as f64 * ratio) as u32;
    PNG_DIMENSION_LADDER
        .iter()
        .copied()
        .filter(|&d| d < cur_dim)
        .find(|&d| d <= est_dim)
        .unwrap_or_else(|| {
            PNG_DIMENSION_LADDER
                .iter()
                .copied()
                .find(|&d| d < cur_dim)
                .unwrap_or(DISPLAY_MIN_DIMENSION_PX)
        })
}

/// Number of rows per band when writing PNG; the cancellation token is checked between bands.
const PNG_ENCODE_BAND_ROWS: usize = 64;

/// Encodes RGBA8 to PNG in row bands via `png::StreamWriter` so cancellation can
/// happen between bands (rather than in a single monolithic call). Returns the file size in bytes.
fn encode_png_banded(
    image: &image::DynamicImage,
    path: &Path,
    settings: PngEncodeSettings,
    cancel_token: Option<&CancellationToken>,
) -> Result<u64, OrthoImportError> {
    let is_cancelled = || cancel_token.map(|t| t.is_cancelled()).unwrap_or(false);
    let owned;
    let rgba: &image::RgbaImage = match image.as_rgba8() {
        Some(r) => r,
        None => {
            owned = image.to_rgba8();
            &owned
        }
    };
    let (w, h) = rgba.dimensions();
    let file = File::create(path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create display.png file: {}", e))
    })?;
    let writer = CancellableWriter::new(BufWriter::new(file), cancel_token);
    // Technical reason for `let mut encoder`: `png::Encoder::set_*` configuration methods require `&mut self`.
    let mut encoder = png::Encoder::new(writer, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(settings.compression);
    encoder.set_filter(settings.filter);
    encoder.set_adaptive_filter(settings.adaptive);

    let map_err = |what: &str, e: String| -> OrthoImportError {
        if is_cancelled() {
            OrthoImportError::Dibatalkan
        } else {
            OrthoImportError::InternalError(format!("{}: {}", what, e))
        }
    };

    // Technical reason for `let mut png_writer`: `png::Writer::stream_writer` requires `&mut self`.
    let mut png_writer = encoder
        .write_header()
        .map_err(|e| map_err("Failed to write PNG header", e.to_string()))?;
    {
        // Technical reason for `let mut stream`: `std::io::Write::write_all` on `png::StreamWriter` requires `&mut self`.
        let mut stream = png_writer
            .stream_writer()
            .map_err(|e| map_err("Failed to open PNG stream", e.to_string()))?;
        let row_bytes = w as usize * 4;
        rgba.as_raw()
            .chunks(row_bytes * PNG_ENCODE_BAND_ROWS)
            .try_for_each(|band| {
                if is_cancelled() {
                    return Err(OrthoImportError::Dibatalkan);
                }
                stream
                    .write_all(band)
                    .map_err(|e| map_err("Failed to write PNG band", e.to_string()))
            })?;
        stream
            .finish()
            .map_err(|e| map_err("Failed to finalize PNG stream", e.to_string()))?;
    }
    png_writer
        .finish()
        .map_err(|e| map_err("Failed to finalize PNG", e.to_string()))?;

    Ok(fs::metadata(path).map(|m| m.len()).unwrap_or(0))
}

/// Adaptive loop for alpha PNG: encode, then jump quadratically to the next rung
/// until size <= `limit_bytes` or the 1,024 px floor is reached. Always resizes
/// from the original in-memory canvas.
fn adaptive_encode_png(
    image: &image::DynamicImage,
    target_dir: &Path,
    cancel_token: Option<&CancellationToken>,
    limit_bytes: u64,
    settings: PngEncodeSettings,
) -> Result<AdaptiveEncodeResult, OrthoImportError> {
    let display_png = target_dir.join("display.png");
    let (orig_w, orig_h) = (image.width(), image.height());
    let max_orig_dim = orig_w.max(orig_h);
    let limit_mib = limit_bytes as f64 / (1024 * 1024) as f64;

    let step = std::iter::repeat(()).try_fold(
        png_initial_dimension(max_orig_dim),
        |cur_dim, ()| -> ControlFlow<Result<AdaptiveEncodeResult, OrthoImportError>, u32> {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return ControlFlow::Break(Err(OrthoImportError::Dibatalkan));
            }

            let resized = if cur_dim >= max_orig_dim {
                image.clone()
            } else {
                match resample_dynamic_image_box_filter(image, cur_dim) {
                    Ok(img) => img,
                    Err(err) => return ControlFlow::Break(Err(err)),
                }
            };
            let (tw, th) = (resized.width(), resized.height());
            let size = match encode_png_banded(&resized, &display_png, settings, cancel_token) {
                Ok(sz) => sz,
                Err(err) => return ControlFlow::Break(Err(err)),
            };

            if size <= limit_bytes || cur_dim <= DISPLAY_MIN_DIMENSION_PX {
                let warnings: Vec<String> = [
                    (tw < orig_w || th < orig_h).then(|| {
                        format!(
                            "PNG preview resolution was adjusted to {}x{} to fit within the {} MiB limit",
                            tw, th, limit_mib
                        )
                    }),
                    (tw.max(th) < 2048).then(|| {
                        format!(
                            "Warning: Final PNG preview resolution ({}x{}) is below 2,048 pixels",
                            tw, th
                        )
                    }),
                ]
                .into_iter()
                .flatten()
                .collect();

                return ControlFlow::Break(Ok(AdaptiveEncodeResult {
                    display_size_bytes: size,
                    final_dimensions: [tw, th],
                    format: "png".to_string(),
                    warnings,
                }));
            }

            ControlFlow::Continue(png_next_dimension(cur_dim, size, limit_bytes))
        },
    );

    match step {
        ControlFlow::Break(result) => result,
        ControlFlow::Continue(_) => unreachable!("PNG adaptive ladder terminates at floor"),
    }
}

/// Writes a single JPEG attempt to disk with cancellation monitoring.
fn encode_jpeg_attempt(
    resized: &image::RgbImage,
    display_jpg: &Path,
    quality: u8,
    cancel_token: Option<&CancellationToken>,
) -> Result<u64, OrthoImportError> {
    if cancel_token.is_some_and(CancellationToken::is_cancelled) {
        return Err(OrthoImportError::Dibatalkan);
    }

    let file = File::create(display_jpg).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create display.jpg file: {}", e))
    })?;
    let buf_writer = BufWriter::new(file);
    // Technical reason for `let mut writer`: `std::io::Write` trait and `JpegEncoder` require a mutable reference.
    let mut writer = CancellableWriter::new(buf_writer, cancel_token);

    // Technical reason for `let mut encoder`: `JpegEncoder::encode_image` requires `&mut self`.
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality);
    encoder.encode_image(resized).map_err(|e| {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return OrthoImportError::Dibatalkan;
        }
        OrthoImportError::InternalError(format!("Failed to encode JPEG: {}", e))
    })?;
    writer.flush().map_err(|e| {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return OrthoImportError::Dibatalkan;
        }
        OrthoImportError::InternalError(format!("Failed to flush JPEG writer: {}", e))
    })?;

    Ok(fs::metadata(display_jpg).map(|m| m.len()).unwrap_or(0))
}

/// Purely builds the final adaptive JPEG result along with its list of resolution warnings.
fn build_jpeg_result(
    size: u64,
    tw: u32,
    th: u32,
    orig_w: u32,
    orig_h: u32,
    quality: u8,
) -> AdaptiveEncodeResult {
    let warnings: Vec<String> = [
        (tw < orig_w || th < orig_h).then(|| {
            format!(
                "Display resolution was adapted to {}x{} (quality {})",
                tw, th, quality
            )
        }),
        (tw.max(th) < 2048).then(|| {
            format!(
                "Warning: Final JPEG preview resolution ({}x{}) is below 2,048 pixels",
                tw, th
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();

    AdaptiveEncodeResult {
        display_size_bytes: size,
        final_dimensions: [tw, th],
        format: "jpg".to_string(),
        warnings,
    }
}

/// Generates an adaptive display file (`display.jpg` or `display.png`) under strict constraints:
/// - JPEG: maximum limit of 5 MiB (`DISPLAY_MAX_BYTES_JPEG`).
/// - PNG (images with alpha transparency): maximum limit of 10 MiB (`DISPLAY_MAX_BYTES_PNG_ALPHA`).
///   Reason: lossless PNG on high-entropy aerial imagery cannot fit 2,048 px within 5 MiB,
///   whereas JPEG can.
/// - Dimension ladder (longest side): 4096, 3584, 3072, 2560, 2304, 2048, 1792, 1536, 1280, 1024.
/// - Quadratic estimation: see [`png_next_dimension`].
/// - Downscaling is always performed directly from the original in-memory canvas (`image`).
pub fn adaptive_encode_display(
    image: &image::DynamicImage,
    target_dir: &Path,
    has_alpha: bool,
    cancel_token: Option<&CancellationToken>,
) -> Result<AdaptiveEncodeResult, OrthoImportError> {
    if has_alpha {
        adaptive_encode_png(
            image,
            target_dir,
            cancel_token,
            display_limit_bytes(true),
            PngEncodeSettings::default(),
        )
    } else {
        // JPEG encoding: quality first, then dimension (lazy short-circuit via ControlFlow::Break)
        let display_jpg = target_dir.join("display.jpg");
        let rgb_img = image.to_rgb8();
        let (orig_w, orig_h) = (rgb_img.width(), rgb_img.height());

        let quality_candidates = [85u8, 80u8, 75u8, 70u8];
        let dimension_candidates = [
            DISPLAY_TARGET_DIMENSION_PX.min(orig_w.max(orig_h)),
            3072,
            2048,
            1536,
            1024,
        ];

        let search = dimension_candidates.into_iter().try_for_each(|dim| {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return ControlFlow::Break(Err(OrthoImportError::Dibatalkan));
            }

            let resized = if dim >= orig_w.max(orig_h) {
                rgb_img.clone()
            } else {
                match resample_rgb_image_box_filter(&rgb_img, dim) {
                    Ok(img) => img,
                    Err(err) => return ControlFlow::Break(Err(err)),
                }
            };
            let (tw, th) = (resized.width(), resized.height());

            quality_candidates.into_iter().try_for_each(|quality| {
                match encode_jpeg_attempt(&resized, &display_jpg, quality, cancel_token) {
                    Err(err) => ControlFlow::Break(Err(err)),
                    Ok(size) if size <= DISPLAY_MAX_BYTES_JPEG => ControlFlow::Break(Ok(
                        build_jpeg_result(size, tw, th, orig_w, orig_h, quality),
                    )),
                    Ok(_) => ControlFlow::Continue(()),
                }
            })
        });

        match search {
            ControlFlow::Break(result) => result,
            ControlFlow::Continue(()) => {
                let size = fs::metadata(&display_jpg).map(|m| m.len()).unwrap_or(0);
                Ok(AdaptiveEncodeResult {
                    display_size_bytes: size,
                    final_dimensions: [orig_w, orig_h],
                    format: "jpg".to_string(),
                    warnings: Vec::new(),
                })
            }
        }
    }
}
