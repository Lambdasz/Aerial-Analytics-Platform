//! Isolated wrapper around the `jpeg-decoder` crate to support DCT-domain scaling (`scale(w, h)`).
//!
//! Structs & Functions:
//! - `JpegIdctDecoded`: Stores dimensions and pixel buffer from IDCT decoding.
//! - `decode_jpeg_with_idct_scale`: Decodes JPEG files directly at 1/2, 1/4, or 1/8 scale to save memory (with special handling for Progressive JPEG).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub use super::jpeg_decoder_struct::JpegIdctDecoded;
use crate::modules::module_03::error::OrthoImportError;

/// Decodes a JPEG file with IDCT scaling factors of 1/2, 1/4, or 1/8
/// based on the ratio to `max_target_dim`.
///
/// Important note:
/// If the image is a Progressive JPEG (SOF2), `decoder.scale()` is intentionally NOT called
/// because `jpeg-decoder` rejects scaling on progressive scans (`ProgressiveWithScale`).
/// Progressive images are decoded at full resolution and then streamed to `StreamingResampler` for downscaling.
pub fn decode_jpeg_with_idct_scale(
    source_path: &Path,
    max_target_dim: u32,
) -> Result<JpegIdctDecoded, OrthoImportError> {
    let file = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to open JPEG file: {}", e)))?;
    let buf_reader = BufReader::new(file);

    // Technical reason for `let mut decoder`: `jpeg_decoder::Decoder` requires `&mut self` for read_info/scale/decode.
    let mut decoder = jpeg_decoder::Decoder::new(buf_reader);
    decoder.read_info().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to read JPEG header info: {}", e))
    })?;

    let info = decoder.info().ok_or_else(|| {
        OrthoImportError::FileKorup("JPEG header does not contain image info".to_string())
    })?;
    let (orig_w, orig_h) = (info.width as u32, info.height as u32);

    let is_progressive = info.coding_process == jpeg_decoder::CodingProcess::DctProgressive;

    // For Progressive JPEG: do not call decoder.scale() because the jpeg-decoder crate
    // explicitly rejects scaling on progressive scans (ProgressiveWithScale error).
    // Instead, decode at full resolution and let StreamingResampler handle downscaling.
    let (actual_w, actual_h) =
        if !is_progressive && orig_w.max(orig_h) > max_target_dim && max_target_dim > 0 {
            let longest = orig_w.max(orig_h);
            let scale = max_target_dim as f32 / longest as f32;
            let tw = ((orig_w as f32 * scale).round() as u16).max(1);
            let th = ((orig_h as f32 * scale).round() as u16).max(1);
            decoder.scale(tw, th).map_err(|e| {
                OrthoImportError::InternalError(format!("Failed to set IDCT scale: {}", e))
            })?
        } else {
            (orig_w as u16, orig_h as u16)
        };

    let decoded_pixels = decoder
        .decode()
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to decode JPEG: {}", e)))?;

    // Normalize pixel format: if Grayscale (L8), expand to 8-bit RGB (3 bytes per pixel)
    let pixels = if info.pixel_format == jpeg_decoder::PixelFormat::L8 {
        decoded_pixels.into_iter().flat_map(|p| [p, p, p]).collect()
    } else {
        decoded_pixels
    };

    Ok(JpegIdctDecoded {
        width: actual_w as u32,
        height: actual_h as u32,
        pixels,
    })
}
