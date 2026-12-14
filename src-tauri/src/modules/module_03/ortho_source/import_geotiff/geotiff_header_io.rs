//! Fast-fail GeoTIFF header validation, special tag extraction, and overview IFD selection.

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use tiff::decoder::ifd::Value;
use tiff::decoder::{ChunkType, Decoder};
use tiff::tags::Tag;
use tiff::ColorType;

use super::super::ortho_constants::{
    DISPLAY_TARGET_DIMENSION_PX, MAX_OPTION_B_PIXELS, MAX_TIFF_DIMENSION_PX,
    MAX_TIFF_FILE_SIZE_BYTES,
};
use super::super::ortho_metadata_struct::TiffTechnicalDetails;
use super::geotiff_radiometry_io::detect_black_border_nodata;
use super::geotiff_struct::GeoTiffHeaderSummary;
use crate::modules::module_03::error::OrthoImportError;

/// Validates file existence, size ceiling (250 MB), and TIFF/BigTIFF magic bytes.
fn validate_geotiff_file_limits(path: &Path) -> Result<(), OrthoImportError> {
    if !path.exists() {
        return Err(OrthoImportError::FileKorup(format!(
            "GeoTIFF file not found: {}",
            path.display()
        )));
    }

    let size = fs::metadata(path)
        .map_err(|e| {
            OrthoImportError::InternalError(format!("Failed to read file metadata: {}", e))
        })?
        .len();
    if size > MAX_TIFF_FILE_SIZE_BYTES {
        let size_mb = size as f64 / (1024.0 * 1024.0);
        return Err(OrthoImportError::MelebihiBatas {
            width: 0,
            height: 0,
            max_dimension: 0,
            message: format!(
                "File size {:.1} MB exceeds the 250 MB maximum limit for Option B import",
                size_mb
            ),
        });
    }

    // Technical reason for `let mut file` & `let mut header`: `std::io::Read::read` requires `&mut self` & `&mut [u8]`.
    let mut file = File::open(path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to open GeoTIFF file: {}", e))
    })?;
    let mut header = [0u8; 8];
    let bytes_read = file
        .read(&mut header)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to read file header: {}", e)))?;
    if bytes_read < 4 {
        return Err(OrthoImportError::FileKorup(
            "File is too small to be a valid TIFF file".to_string(),
        ));
    }

    let valid_magic = matches!(
        header[0..4],
        [0x49, 0x49, 0x2A, 0x00]
            | [0x4D, 0x4D, 0x00, 0x2A]
            | [0x49, 0x49, 0x2B, 0x00]
            | [0x4D, 0x4D, 0x00, 0x2B]
    );
    if !valid_magic {
        return Err(OrthoImportError::FormatTidakDidukung(
            "File signature is not a valid TIFF or BigTIFF format".to_string(),
        ));
    }
    Ok(())
}

/// Validates TIFF width, height, per-side limit (25,000 px), and megapixel ceiling (500 MP).
fn validate_tiff_dimensions(width: u32, height: u32) -> Result<(), OrthoImportError> {
    if width == 0 || height == 0 {
        return Err(OrthoImportError::FileKorup(
            "TIFF image dimensions are zero".to_string(),
        ));
    }
    if width > MAX_TIFF_DIMENSION_PX || height > MAX_TIFF_DIMENSION_PX {
        return Err(OrthoImportError::MelebihiBatas {
            width,
            height,
            max_dimension: MAX_TIFF_DIMENSION_PX,
            message: format!(
                "Image dimensions {}x{} pixels exceed the 25,000-pixel per-side limit",
                width, height
            ),
        });
    }
    let total_pixels = (width as u64) * (height as u64);
    if total_pixels > MAX_OPTION_B_PIXELS {
        return Err(OrthoImportError::MelebihiBatas {
            width,
            height,
            max_dimension: MAX_TIFF_DIMENSION_PX,
            message: format!(
                "Total pixel count {:.1} MP exceeds the 500 Megapixel limit",
                total_pixels as f64 / 1_000_000.0
            ),
        });
    }
    Ok(())
}

/// Validates PlanarConfiguration, PhotometricInterpretation, and Compression tags.
/// Returns `is_min_is_white` (true when PhotometricInterpretation == 0).
fn validate_tiff_tags<R: Read + Seek>(decoder: &mut Decoder<R>) -> Result<bool, OrthoImportError> {
    if let Ok(val) = decoder.get_tag(Tag::PlanarConfiguration) {
        if matches!(val, Value::Short(2) | Value::Unsigned(2)) {
            return Err(OrthoImportError::FormatTidakDidukung(
                "PlanarConfiguration 2 (separate planes) is not supported. Please convert to Chunky format (PlanarConfiguration 1).".to_string(),
            ));
        }
    }

    let comp_id = decoder.get_tag_u32(Tag::Compression).unwrap_or(1);
    let photo_val = match decoder.get_tag(Tag::PhotometricInterpretation).ok() {
        Some(Value::Short(v)) => Some(v as u32),
        Some(Value::Unsigned(v)) => Some(v),
        _ => None,
    };

    if photo_val == Some(3) {
        return Err(OrthoImportError::FormatTidakDidukung(
            "PhotometricInterpretation Palette (3) is not supported for orthophotos. Please convert to RGB/RGBA.".to_string(),
        ));
    }
    if photo_val == Some(5) {
        return Err(OrthoImportError::FormatTidakDidukung(
            "PhotometricInterpretation CMYK (5) is not supported for map display. Please convert to RGB.".to_string(),
        ));
    }
    if photo_val == Some(6) && comp_id != 7 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "PhotometricInterpretation YCbCr (6) is only supported with JPEG compression (7)."
                .to_string(),
        ));
    }

    if !matches!(comp_id, 1 | 5 | 7 | 8 | 32773 | 32946) {
        let comp_name = detect_compression_name(decoder);
        return Err(OrthoImportError::KompresiTidakDidukung(format!(
            "Compression method '{}' (ID {}) is not supported by the pure Rust decoder. Please use Deflate, LZW, JPEG, PackBits, or Uncompressed.",
            comp_name, comp_id
        )));
    }
    Ok(photo_val == Some(0))
}

/// Pure: Extracts `(bit_depth, samples_per_pixel)` from `ColorType` and enforces 8/16-bit depth.
fn validate_tiff_color_type(color_type: ColorType) -> Result<(u32, u32), OrthoImportError> {
    let (bit_depth, samples_per_pixel) = match color_type {
        ColorType::Gray(b) => (b as u32, 1u32),
        ColorType::RGB(b) => (b as u32, 3u32),
        ColorType::RGBA(b) => (b as u32, 4u32),
        ColorType::GrayA(b) => (b as u32, 2u32),
        ColorType::YCbCr(b) => (b as u32, 3u32),
        ColorType::Palette(_) => {
            return Err(OrthoImportError::FormatTidakDidukung(
                "Indexed/Palette color format is not supported for orthophotos. Please convert to RGB."
                    .to_string(),
            ));
        }
        ColorType::CMYK(_) => {
            return Err(OrthoImportError::FormatTidakDidukung(
                "CMYK color format is not supported for map display. Please convert to RGB."
                    .to_string(),
            ));
        }
    };

    if bit_depth != 8 && bit_depth != 16 {
        return Err(OrthoImportError::FormatTidakDidukung(format!(
            "Bit depth of {} bits per channel is not supported. Only 8-bit and 16-bit are supported.",
            bit_depth
        )));
    }
    Ok((bit_depth, samples_per_pixel))
}

/// Validates a TIFF file before any staging directory is created on disk.
pub fn validate_geotiff_header_fast(path: &Path) -> Result<GeoTiffHeaderSummary, OrthoImportError> {
    validate_geotiff_file_limits(path)?;

    let file = File::open(path)
        .map_err(|e| OrthoImportError::InternalError(format!("Failed to open TIFF file: {}", e)))?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to seek/read TIFF tags.
    let mut decoder = Decoder::new(BufReader::new(file))?;

    let (width, height) = decoder.dimensions()?;
    validate_tiff_dimensions(width, height)?;
    let is_min_is_white = validate_tiff_tags(&mut decoder)?;
    let (bit_depth, samples_per_pixel) = validate_tiff_color_type(decoder.colortype()?)?;

    let has_alpha = detect_alpha_from_tags(&mut decoder, samples_per_pixel);
    let raw_nodata = detect_nodata_from_tags(&mut decoder);
    let compression_name = detect_compression_name(&mut decoder);
    let nodata_value = raw_nodata.or_else(|| {
        (!has_alpha
            && detect_black_border_nodata(&mut decoder, width, height, samples_per_pixel as usize))
        .then_some(0.0)
    });

    Ok(GeoTiffHeaderSummary {
        width,
        height,
        bit_depth,
        compression_name,
        has_alpha,
        nodata_value,
        is_min_is_white,
    })
}

/// Detects whether an image contains an alpha transparency channel via ExtraSamples or RGBA.
pub(super) fn detect_alpha_from_tags<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    samples_per_pixel: u32,
) -> bool {
    let has_extra_alpha = match decoder.get_tag(Tag::ExtraSamples).ok() {
        Some(Value::Short(1 | 2) | Value::Unsigned(1 | 2)) => true,
        Some(Value::List(list)) => list
            .into_iter()
            .any(|item| matches!(item, Value::Short(1 | 2) | Value::Unsigned(1 | 2))),
        _ => false,
    };
    if has_extra_alpha {
        return true;
    }

    let has_u16_alpha = decoder
        .get_tag_u16_vec(Tag::ExtraSamples)
        .is_ok_and(|vals| vals.iter().any(|&v| v == 1 || v == 2));
    if has_u16_alpha {
        return true;
    }

    samples_per_pixel == 4 && matches!(decoder.colortype(), Ok(ColorType::RGBA(_)))
}

/// Detects the numeric nodata value specified in TIFF tag 42113 (GDAL_NODATA), if present.
pub(super) fn detect_nodata_from_tags<R: Read + Seek>(decoder: &mut Decoder<R>) -> Option<f64> {
    let ascii_str = decoder.get_tag_ascii_string(Tag::GdalNodata).ok()?;
    ascii_str.trim().trim_matches('\0').parse::<f64>().ok()
}

/// Translates the numeric TIFF compression tag into a human-readable algorithm name.
pub(super) fn detect_compression_name<R: Read + Seek>(decoder: &mut Decoder<R>) -> String {
    let Ok(comp_val) = decoder.get_tag_u32(Tag::Compression) else {
        return "Unknown".to_string();
    };
    match comp_val {
        1 => "None (Uncompressed)".to_string(),
        2 => "CCITT 1D".to_string(),
        3 => "Group 3 Fax".to_string(),
        4 => "Group 4 Fax".to_string(),
        5 => "LZW".to_string(),
        6 => "Old JPEG".to_string(),
        7 => "JPEG".to_string(),
        8 => "Deflate / Adobe ZIP".to_string(),
        32773 => "PackBits".to_string(),
        32946 => "Deflate (PKZIP)".to_string(),
        34887 => "LERC".to_string(),
        50000 => "ZSTD".to_string(),
        other => format!("Compression ID {}", other),
    }
}

/// Extracts technical GeoTIFF file details to store in SQLite `ortho_image.technical_metadata`.
pub fn extract_tiff_technical_details<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
) -> Result<TiffTechnicalDetails, OrthoImportError> {
    let color_type = decoder.colortype()?;
    let (bit_depth, bands) = match color_type {
        ColorType::Gray(b) => (b as u32, 1u32),
        ColorType::RGB(b) => (b as u32, 3u32),
        ColorType::RGBA(b) => (b as u32, 4u32),
        ColorType::GrayA(b) => (b as u32, 2u32),
        ColorType::YCbCr(b) => (b as u32, 3u32),
        _ => (8, 3),
    };
    let sample_format = if bit_depth == 16 { "uint16" } else { "uint8" }.to_string();

    let (layout, chunk_dimensions, total_chunks) = match decoder.get_chunk_type() {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            let count = decoder.tile_count().unwrap_or(0);
            ("tiled".to_string(), [tw, th], count as u64)
        }
        ChunkType::Strip => {
            let count = decoder.strip_count().unwrap_or(0);
            let rows_per_strip = if count > 0 {
                height.div_ceil(count)
            } else {
                height
            };
            (
                "stripped".to_string(),
                [width, rows_per_strip],
                count as u64,
            )
        }
    };

    let compression = detect_compression_name(decoder);
    let has_alpha = detect_alpha_from_tags(decoder, bands);
    let nodata_value = detect_nodata_from_tags(decoder).or_else(|| {
        (!has_alpha && detect_black_border_nodata(decoder, width, height, bands as usize))
            .then_some(0.0)
    });

    let photometric_interpretation = match color_type {
        ColorType::Gray(_) | ColorType::GrayA(_) => "BlackIsZero (Grayscale)",
        ColorType::RGB(_) | ColorType::RGBA(_) => "RGB",
        _ => "Unknown",
    }
    .to_string();
    let software = decoder.get_tag_ascii_string(Tag::Software).ok();

    Ok(TiffTechnicalDetails {
        bands,
        bit_depth,
        sample_format,
        compression,
        layout,
        chunk_dimensions,
        total_chunks,
        planar_configuration: "Contiguous (Chunky)".to_string(),
        photometric_interpretation,
        has_alpha,
        nodata_value,
        software,
    })
}

/// Checks whether the file contains resolution pyramid (overview) sub-IFDs
/// and selects the IFD index closest to the display target (>= 4,096 px).
pub fn find_best_overview_ifd<R: Read + Seek>(
    decoder: &mut Decoder<R>,
) -> Result<Option<usize>, OrthoImportError> {
    if !decoder.more_images() {
        return Ok(None);
    }

    let best_ifd = std::iter::from_fn(|| {
        if !decoder.more_images() || decoder.next_image().is_err() {
            return None;
        }
        Some(decoder.dimensions().ok().map(|(w, h)| w.max(h)))
    })
    .enumerate()
    .filter_map(|(offset, maybe_longest)| {
        let longest = maybe_longest?;
        (longest >= DISPLAY_TARGET_DIMENSION_PX).then_some((offset + 1, longest))
    })
    .min_by_key(|&(_, longest)| longest)
    .map(|(ifd_idx, _)| ifd_idx);

    let _ = decoder.seek_to_image(0);
    Ok(best_ifd)
}
