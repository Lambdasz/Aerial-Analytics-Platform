//! Pure-Rust GeoTIFF reading and decoding I/O logic using the `tiff` crate.
//!
//! Structs & Functions:
//! - `GeoTiffHeaderSummary`: Summary of technical GeoTIFF header metadata.
//! - `GeoTiffGeoreference`: Internal georeferencing data (tiepoint, pixel scale, EPSG CRS, WGS84 bounding box).
//! - `validate_geotiff_header_fast`: Fast-fail validation of TIFF file headers (magic bytes, size limits, pixel dimensions).
//! - `extract_geotiff_georeference`: Extraction of ModelTiepoint, ModelPixelScale, and GeoKeyDirectory CRS tags.
//! - `extract_tiff_technical_details`: Extraction of technical details for compression, tile layout, and photometric interpretation.
//! - `compute_16bit_percentiles`: Deterministic p0.5 - p99.5 percentile analysis for 16-bit contrast stretching.
//! - `stream_geotiff_to_resampler`: Streams TIFF tiles/strips directly into the resampler without allocating the full image.
//! - `find_best_overview_ifd`: Detects and selects a low-resolution overview pyramid IFD (COG).

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek};
use std::ops::ControlFlow;
use std::path::Path;

use tiff::decoder::ifd::Value;
use tiff::decoder::{ChunkType, Decoder, DecodingResult};
use tiff::tags::Tag;
use tiff::ColorType;

pub use super::geotiff_struct::{GeoTiffGeoreference, GeoTiffHeaderSummary};
use super::job_lifecycle_io::CancellationToken;
use super::ortho_constants::{
    DISPLAY_TARGET_DIMENSION_PX, MAX_OPTION_B_PIXELS, MAX_TIFF_DIMENSION_PX,
    MAX_TIFF_FILE_SIZE_BYTES,
};
use super::ortho_metadata_struct::TiffTechnicalDetails;
use super::streaming_resampler_logic::StreamingResampler;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::geometry::geospatial_projection_logic::compute_wgs84_envelope_from_corners;

// ============================================================================
// 1. FAST-FAIL HEADER VALIDATION
// ============================================================================

/// Validates a TIFF file before any staging directory is created on disk.
///
/// Checks file size (<= 250 MB), magic bytes (II*, MM*, II+, MM+),
/// pixel dimensions (<= 25,000 px per side), and megapixel limit (<= 500 MP).
pub fn validate_geotiff_header_fast(path: &Path) -> Result<GeoTiffHeaderSummary, OrthoImportError> {
    if !path.exists() {
        return Err(OrthoImportError::FileKorup(format!(
            "GeoTIFF file not found: {}",
            path.display()
        )));
    }

    let meta = fs::metadata(path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to read file metadata: {}", e))
    })?;
    let size = meta.len();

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

    // Check magic bytes (first 8 bytes)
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

    let is_little_endian_tiff = header[0..4] == [0x49, 0x49, 0x2A, 0x00];
    let is_big_endian_tiff = header[0..4] == [0x4D, 0x4D, 0x00, 0x2A];
    let is_little_endian_bigtiff = header[0..4] == [0x49, 0x49, 0x2B, 0x00];
    let is_big_endian_bigtiff = header[0..4] == [0x4D, 0x4D, 0x00, 0x2B];

    if !is_little_endian_tiff
        && !is_big_endian_tiff
        && !is_little_endian_bigtiff
        && !is_big_endian_bigtiff
    {
        return Err(OrthoImportError::FormatTidakDidukung(
            "File signature is not a valid TIFF or BigTIFF format".to_string(),
        ));
    }

    // Open the file with the tiff Decoder to read IFD0
    let file = File::open(path)
        .map_err(|e| OrthoImportError::InternalError(format!("Failed to open TIFF file: {}", e)))?;
    let reader = BufReader::new(file);
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to seek/read TIFF tags.
    let mut decoder = Decoder::new(reader)?;

    let (width, height) = decoder.dimensions()?;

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

    // 1. Check PlanarConfiguration (Tag 284): 1=Chunky (supported), 2=Planar (rejected)
    if let Ok(val) = decoder.get_tag(Tag::PlanarConfiguration) {
        let is_planar = matches!(val, Value::Short(2) | Value::Unsigned(2));
        if is_planar {
            return Err(OrthoImportError::FormatTidakDidukung(
                "PlanarConfiguration 2 (separate planes) is not supported. Please convert to Chunky format (PlanarConfiguration 1).".to_string(),
            ));
        }
    }

    // 2. Check PhotometricInterpretation (Tag 262) & Compression (Tag 259)
    let comp_id = decoder.get_tag_u32(Tag::Compression).unwrap_or(1);
    let photo_val = if let Ok(val) = decoder.get_tag(Tag::PhotometricInterpretation) {
        match val {
            Value::Short(v) => Some(v as u32),
            Value::Unsigned(v) => Some(v),
            _ => None,
        }
    } else {
        None
    };

    if let Some(photo) = photo_val {
        if photo == 3 {
            return Err(OrthoImportError::FormatTidakDidukung(
                "PhotometricInterpretation Palette (3) is not supported for orthophotos. Please convert to RGB/RGBA.".to_string(),
            ));
        }
        if photo == 5 {
            return Err(OrthoImportError::FormatTidakDidukung(
                "PhotometricInterpretation CMYK (5) is not supported for map display. Please convert to RGB.".to_string(),
            ));
        }
        if photo == 6 && comp_id != 7 {
            return Err(OrthoImportError::FormatTidakDidukung(
                "PhotometricInterpretation YCbCr (6) is only supported with JPEG compression (7)."
                    .to_string(),
            ));
        }
    }

    let is_min_is_white = photo_val == Some(0);

    // 3. Validate Compression: 1=None, 5=LZW, 7=JPEG, 8=Deflate, 32773=PackBits, 32946=PKZIP Deflate
    match comp_id {
        1 | 5 | 7 | 8 | 32773 | 32946 => {}
        _ => {
            let comp_name = detect_compression_name(&mut decoder);
            return Err(OrthoImportError::KompresiTidakDidukung(format!(
                "Compression method '{}' (ID {}) is not supported by the pure Rust decoder. Please use Deflate, LZW, JPEG, PackBits, or Uncompressed.",
                comp_name, comp_id
            )));
        }
    }

    let color_type = decoder.colortype()?;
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

    // Detect ExtraSamples (Tag 338) for alpha
    let has_alpha = detect_alpha_from_tags(&mut decoder, samples_per_pixel);

    // Detect GDAL_NODATA (Tag 42113) then fall back to drone black-border detection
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

// ============================================================================
// 2. GEOREFERENCING EXTRACTION & WGS84 REPROJECTION
// ============================================================================

/// Extracts tiepoint coordinates, pixel scale, and GeoKey directory to compute
/// the WGS84 bounding box `[[south, west], [north, east]]`.
pub fn extract_geotiff_georeference<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
) -> Result<GeoTiffGeoreference, OrthoImportError> {
    // 1. Check rotation / affine matrix (Tag 34264)
    if let Ok(transform_matrix) = decoder.get_tag_f64_vec(Tag::ModelTransformationTag) {
        if transform_matrix.len() >= 16 {
            let m01 = transform_matrix[1];
            let m10 = transform_matrix[4];
            if m01.abs() > 1e-9 || m10.abs() > 1e-9 {
                let rot_rad = m01.atan2(transform_matrix[0]);
                return Err(OrthoImportError::RotasiTidakDidukung(rot_rad));
            }
        }
    }

    // 2. Read ModelTiepointTag (Tag 33922)
    let tiepoints = decoder
        .get_tag_f64_vec(Tag::ModelTiepointTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "ModelTiepointTag (33922) was not found in the TIFF file".to_string(),
            )
        })?;

    if tiepoints.len() < 6 {
        return Err(OrthoImportError::FileKorup(
            "ModelTiepointTag must contain at least 6 coordinate values (I, J, K, X, Y, Z)"
                .to_string(),
        ));
    }

    let i_pixel = tiepoints[0];
    let j_pixel = tiepoints[1];
    let x_origin_raw = tiepoints[3];
    let y_origin_raw = tiepoints[4];

    // 3. Read ModelPixelScaleTag (Tag 33550)
    let pixel_scales = decoder
        .get_tag_f64_vec(Tag::ModelPixelScaleTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "ModelPixelScaleTag (33550) was not found in the TIFF file".to_string(),
            )
        })?;

    if pixel_scales.len() < 2 {
        return Err(OrthoImportError::FileKorup(
            "ModelPixelScaleTag must contain at least 2 values (ScaleX, ScaleY)".to_string(),
        ));
    }

    let scale_x = pixel_scales[0];
    let scale_y = pixel_scales[1];

    if scale_x <= 0.0 || scale_y <= 0.0 {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Invalid pixel scale: ScaleX={}, ScaleY={}",
            scale_x, scale_y
        )));
    }

    // Adjust origin if the tiepoint is not located at (0, 0)
    let x_origin = x_origin_raw - i_pixel * scale_x;
    let y_origin = y_origin_raw + j_pixel * scale_y;

    // 4. Read GeoKeyDirectoryTag (Tag 34735)
    let geokeys_raw = decoder
        .get_tag_u16_vec(Tag::GeoKeyDirectoryTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "GeoKeyDirectoryTag (34735) was not found in the TIFF file".to_string(),
            )
        })?;

    let (raster_type, crs_code) = parse_geokeys(&geokeys_raw)?;

    let is_point_raster = raster_type == 2;
    let half_x = if is_point_raster { 0.5 } else { 0.0 };
    let half_y = if is_point_raster { 0.5 } else { 0.0 };

    // 5. Compute the 4 image corners in the source projected coordinate system
    let x_min = x_origin - half_x * scale_x;
    let x_max = x_origin + (width as f64 - half_x) * scale_x;
    let y_max = y_origin + half_y * scale_y;
    let y_min = y_origin - (height as f64 - half_y) * scale_y;

    let corners = [
        (x_min, y_max), // Top-Left
        (x_max, y_max), // Top-Right
        (x_min, y_min), // Bottom-Left
        (x_max, y_min), // Bottom-Right
    ];

    // 6. Reproject all four corners to WGS84 to obtain the bounding box envelope
    let bounds = compute_wgs84_envelope_from_corners(&corners, crs_code)?;

    let crs_string = format_crs_name(crs_code);

    Ok(GeoTiffGeoreference {
        crs_code,
        crs_string,
        bounds,
    })
}

/// Parses GeoKey entries from the `u16` GeoKeyDirectoryTag array.
///
/// Header format: `[DirectoryVersion, KeyRevision, MinorRevision, NumberOfKeys]`
/// Each key: `[KeyID, TIFFTagLocation, Count, Value_Offset]`
fn parse_geokeys(keys: &[u16]) -> Result<(u16, u32), OrthoImportError> {
    if keys.len() < 4 {
        return Err(OrthoImportError::FileKorup(
            "GeoKeyDirectoryTag header is incomplete (fewer than 4 values)".to_string(),
        ));
    }

    let num_keys = keys[3] as usize;
    if keys.len() < 4 + num_keys * 4 {
        return Err(OrthoImportError::FileKorup(
            "GeoKeyDirectoryTag is truncated (key count mismatch)".to_string(),
        ));
    }

    let (raster_type, projected_crs, geographic_crs) = keys[4..4 + num_keys * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|entry| entry[1] == 0)
        .fold(
            (1u16, None::<u32>, None::<u32>),
            |(raster, proj, geo), entry| match entry[0] {
                // GTRasterTypeGeoKey (1 = PixelIsArea, 2 = PixelIsPoint)
                1025 => (entry[3], proj, geo),
                // GeographicTypeGeoKey (e.g. 4326)
                2048 => (raster, proj, Some(entry[3] as u32)),
                // ProjectedCSTypeGeoKey (32767 = user-defined, not a concrete EPSG code)
                3072 if entry[3] != 32767 => (raster, Some(entry[3] as u32), geo),
                _ => (raster, proj, geo),
            },
        );

    let crs_code = if let Some(proj) = projected_crs {
        proj
    } else if let Some(geo) = geographic_crs {
        geo
    } else {
        return Err(OrthoImportError::CrsTidakDidukung(
            "Coordinate reference system (CRS) code was not found in GeoKeyDirectory".to_string(),
        ));
    };

    Ok((raster_type, crs_code))
}

/// Formats a numeric EPSG code into a descriptive human-readable CRS string.
fn format_crs_name(code: u32) -> String {
    match code {
        4326 => "EPSG:4326 (WGS84 Geodetic)".to_string(),
        3857 => "EPSG:3857 (Web Mercator)".to_string(),
        32601..=32660 => format!("EPSG:{} (UTM Zone {}N)", code, code - 32600),
        32701..=32760 => format!("EPSG:{} (UTM Zone {}S)", code, code - 32700),
        other => format!("EPSG:{}", other),
    }
}

// ============================================================================
// 3. TECHNICAL DETAILS & SPECIAL TAG EXTRACTION
// ============================================================================

/// Detects whether an image contains an alpha transparency channel by inspecting ExtraSamples tags or RGBA color type.
fn detect_alpha_from_tags<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    samples_per_pixel: u32,
) -> bool {
    // Tag 338: ExtraSamples
    if let Ok(val) = decoder.get_tag(Tag::ExtraSamples) {
        match val {
            Value::Short(1 | 2) | Value::Unsigned(1 | 2) => return true,
            Value::List(list) => {
                if list
                    .into_iter()
                    .any(|item| matches!(item, Value::Short(1 | 2) | Value::Unsigned(1 | 2)))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    if let Ok(extra_samples) = decoder.get_tag_u16_vec(Tag::ExtraSamples) {
        if extra_samples.iter().any(|&v| v == 1 || v == 2) {
            return true;
        }
    }

    // If channels >= 4 and pure RGBA colortype
    if samples_per_pixel == 4 {
        if let Ok(ColorType::RGBA(_)) = decoder.colortype() {
            return true;
        }
    }

    false
}

/// Detects the numeric nodata value specified in TIFF tag 42113 (GDAL_NODATA), if present.
fn detect_nodata_from_tags<R: Read + Seek>(decoder: &mut Decoder<R>) -> Option<f64> {
    // Tag 42113: GDAL_NODATA
    if let Ok(ascii_str) = decoder.get_tag_ascii_string(Tag::GdalNodata) {
        let cleaned = ascii_str.trim().trim_matches('\0');
        if let Ok(parsed) = cleaned.parse::<f64>() {
            return Some(parsed);
        }
    }
    None
}

/// Translates the numeric TIFF compression tag into a human-readable algorithm name.
fn detect_compression_name<R: Read + Seek>(decoder: &mut Decoder<R>) -> String {
    if let Ok(comp_val) = decoder.get_tag_u32(Tag::Compression) {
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
    } else {
        "Unknown".to_string()
    }
}

/// Checks whether the GeoTIFF image corners are pure black (0, 0, 0),
/// indicating drone flight NoData border padding without an explicit GDAL_NODATA tag.
fn detect_black_border_nodata<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    channels: usize,
) -> bool {
    let chunk_type = decoder.get_chunk_type();

    let check_pixel_is_black = |data: &[u8], ch: usize| -> bool {
        if ch >= 3 {
            data[0] <= 2 && data[1] <= 2 && data[2] <= 2
        } else if ch >= 1 {
            data[0] <= 2
        } else {
            false
        }
    };

    let check_pixel_is_black_u16 = |data: &[u16], ch: usize| -> bool {
        if ch >= 3 {
            data[0] <= 500 && data[1] <= 500 && data[2] <= 500
        } else if ch >= 1 {
            data[0] <= 500
        } else {
            false
        }
    };

    let count_chunk_offsets = |chunk_res: &DecodingResult, offsets: &[usize]| -> (usize, usize) {
        offsets
            .iter()
            .fold((0usize, 0usize), |(checked, black), &idx| match chunk_res {
                DecodingResult::U8(bytes) if idx + channels <= bytes.len() => (
                    checked + 1,
                    black
                        + usize::from(check_pixel_is_black(&bytes[idx..idx + channels], channels)),
                ),
                DecodingResult::U16(words) if idx + channels <= words.len() => (
                    checked + 1,
                    black
                        + usize::from(check_pixel_is_black_u16(
                            &words[idx..idx + channels],
                            channels,
                        )),
                ),
                _ => (checked, black),
            })
    };

    let (checked_corners, black_corners) = match chunk_type {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            if tw == 0 || th == 0 {
                return false;
            }
            let tiles_across = width.div_ceil(tw);

            let corner_coords = [
                (0u32, 0u32),
                (width.saturating_sub(1), 0u32),
                (0u32, height.saturating_sub(1)),
                (width.saturating_sub(1), height.saturating_sub(1)),
            ];

            corner_coords
                .into_iter()
                .fold((0usize, 0usize), |(checked, black), (cx, cy)| {
                    let tc = cx / tw;
                    let tr = cy / th;
                    let chunk_idx = tr * tiles_across + tc;

                    let px_in_tile_x = (cx % tw) as usize;
                    let px_in_tile_y = (cy % th) as usize;

                    let (data_w, _data_h) = decoder.chunk_data_dimensions(chunk_idx);
                    let data_w = if data_w > 0 {
                        data_w as usize
                    } else {
                        tw as usize
                    };

                    let Ok(chunk_res) = decoder.read_chunk(chunk_idx) else {
                        return (checked, black);
                    };
                    let idx = (px_in_tile_y * data_w + px_in_tile_x) * channels;
                    let is_black = match chunk_res {
                        DecodingResult::U8(bytes) => {
                            idx + channels <= bytes.len()
                                && check_pixel_is_black(&bytes[idx..idx + channels], channels)
                        }
                        DecodingResult::U16(words) => {
                            idx + channels <= words.len()
                                && check_pixel_is_black_u16(&words[idx..idx + channels], channels)
                        }
                        _ => false,
                    };
                    (checked + 1, black + usize::from(is_black))
                })
        }
        ChunkType::Strip => {
            let strip_count = decoder.strip_count().unwrap_or(1);
            if strip_count == 0 {
                return false;
            }

            let top_counts = decoder.read_chunk(0).ok().map_or((0, 0), |chunk_res| {
                let (data_w, _data_h) = decoder.chunk_data_dimensions(0);
                let data_w = if data_w > 0 {
                    data_w as usize
                } else {
                    width as usize
                };
                count_chunk_offsets(&chunk_res, &[0, data_w.saturating_sub(1) * channels])
            });

            let bottom_counts = if strip_count > 1 {
                let last_strip = strip_count - 1;
                decoder
                    .read_chunk(last_strip)
                    .ok()
                    .map_or((0, 0), |chunk_res| {
                        let (data_w, data_h) = decoder.chunk_data_dimensions(last_strip);
                        let data_w = if data_w > 0 {
                            data_w as usize
                        } else {
                            width as usize
                        };
                        let last_y = if data_h > 0 { (data_h - 1) as usize } else { 0 };
                        count_chunk_offsets(
                            &chunk_res,
                            &[
                                last_y * data_w * channels,
                                (last_y * data_w + data_w.saturating_sub(1)) * channels,
                            ],
                        )
                    })
            } else {
                (0, 0)
            };

            (
                top_counts.0 + bottom_counts.0,
                top_counts.1 + bottom_counts.1,
            )
        }
    };

    checked_corners >= 2 && black_corners >= 2
}

/// Extracts technical GeoTIFF file details to store in the `technical_metadata` column of the SQLite `ortho_image` table.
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

    let sample_format = match bit_depth {
        16 => "uint16".to_string(),
        _ => "uint8".to_string(),
    };

    let chunk_type = decoder.get_chunk_type();
    let (layout, chunk_dimensions, total_chunks) = match chunk_type {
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
        ColorType::Gray(_) | ColorType::GrayA(_) => "BlackIsZero (Grayscale)".to_string(),
        ColorType::RGB(_) | ColorType::RGBA(_) => "RGB".to_string(),
        _ => "Unknown".to_string(),
    };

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

// ============================================================================
// 4. DETERMINISTIC 16-BIT PERCENTILE ANALYSIS (p0.5 - p99.5)
// ============================================================================

/// Maps `tiff::ColorType` to the source pixel channel count.
fn color_type_channels(color_type: ColorType) -> usize {
    match color_type {
        ColorType::Gray(_) => 1,
        ColorType::GrayA(_) => 2,
        ColorType::RGB(_) | ColorType::YCbCr(_) => 3,
        ColorType::RGBA(_) => 4,
        _ => 3,
    }
}

/// Accumulates valid pixels from a single U16 chunk into a 65,536-bin histogram without manual indexing.
fn accumulate_u16_chunk_histogram(
    data: &[u16],
    channels: usize,
    has_alpha: bool,
    nodata_u16: Option<u16>,
    histogram: &mut [u64],
) -> u64 {
    let color_chans = if channels >= 3 { 3 } else { 1 };
    data.chunks_exact(channels)
        .filter(|px| !(has_alpha && channels >= 4 && px[3] == 0))
        .filter(|px| {
            nodata_u16.is_none_or(|nd| {
                if channels >= 3 {
                    !(px[0] == nd && px[1] == nd && px[2] == nd)
                } else {
                    px[0] != nd
                }
            })
        })
        .fold(0u64, |added, px| {
            px[..color_chans]
                .iter()
                .for_each(|&val| histogram[val as usize] += 1);
            added + color_chans as u64
        })
}

/// Computes deterministic contrast percentiles `p0.5` (lo) and `p99.5` (hi)
/// from an evenly distributed grid sample of at least 9 tiles/strips.
///
/// Excludes transparent pixels (alpha=0) and nodata values.
/// Returns `(lo, hi, is_full_range)`.
pub fn compute_16bit_percentiles<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    has_alpha: bool,
    nodata_val: Option<f64>,
) -> Result<(f64, f64, bool), OrthoImportError> {
    // Technical reason for `let mut histogram`: heap-allocated 65,536-bin buffer updated in-place per valid pixel.
    let mut histogram = vec![0u64; 65536];
    let nodata_u16 = nodata_val.map(|nd| nd.round() as u16);

    let chunk_type = decoder.get_chunk_type();
    let chunk_indices: Vec<u32> = match chunk_type {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            let tiles_across = width.div_ceil(tw);
            let tiles_down = height.div_ceil(th);
            let total_tiles = tiles_across * tiles_down;

            if total_tiles <= 64 {
                (0..total_tiles).collect()
            } else {
                let num_samples_x = 8.min(tiles_across);
                let num_samples_y = 8.min(tiles_down);
                (0..num_samples_y)
                    .flat_map(|sy| {
                        let r = if num_samples_y > 1 {
                            (sy * (tiles_down - 1)) / (num_samples_y - 1)
                        } else {
                            0
                        };
                        (0..num_samples_x).map(move |sx| {
                            let c = if num_samples_x > 1 {
                                (sx * (tiles_across - 1)) / (num_samples_x - 1)
                            } else {
                                0
                            };
                            r * tiles_across + c
                        })
                    })
                    // Technical reason for `mut acc`: ordered deduplication accumulator in `Iterator::fold`.
                    .fold(Vec::new(), |mut acc, idx| {
                        if !acc.contains(&idx) {
                            acc.push(idx);
                        }
                        acc
                    })
            }
        }
        ChunkType::Strip => {
            let count = decoder.strip_count().unwrap_or(1);
            if count <= 64 {
                (0..count).collect()
            } else {
                (0..64)
                    .map(|step| (step * (count - 1)) / 63)
                    // Technical reason for `mut acc`: ordered deduplication accumulator in `Iterator::fold`.
                    .fold(Vec::new(), |mut acc, idx| {
                        if !acc.contains(&idx) {
                            acc.push(idx);
                        }
                        acc
                    })
            }
        }
    };

    let start_time = std::time::Instant::now();
    let max_duration = std::time::Duration::from_millis(1500);

    let primary_scan = chunk_indices.iter().copied().try_fold(
        0u64,
        |samples, idx| -> ControlFlow<Result<u64, OrthoImportError>, u64> {
            if start_time.elapsed() > max_duration && samples >= 1000 {
                return ControlFlow::Break(Ok(samples));
            }
            let Ok(DecodingResult::U16(data)) = decoder.read_chunk(idx) else {
                return ControlFlow::Continue(samples);
            };
            let color_type = match decoder.colortype() {
                Ok(ct) => ct,
                Err(err) => return ControlFlow::Break(Err(err.into())),
            };
            let added = accumulate_u16_chunk_histogram(
                &data,
                color_type_channels(color_type),
                has_alpha,
                nodata_u16,
                &mut histogram,
            );
            ControlFlow::Continue(samples + added)
        },
    );

    let primary_samples = match primary_scan {
        ControlFlow::Continue(samples) => samples,
        ControlFlow::Break(res) => res?,
    };

    // If the histogram is still empty (all 64 sampled tiles were nodata/alpha=0), scan additional tiles
    let total_samples = if primary_samples > 0 {
        primary_samples
    } else {
        let total_chunks = match decoder.get_chunk_type() {
            ChunkType::Tile => decoder.tile_count().unwrap_or(0),
            ChunkType::Strip => decoder.strip_count().unwrap_or(0),
        };
        let fallback_scan = (0..total_chunks.min(64))
            .filter(|idx| !chunk_indices.contains(idx))
            .try_fold(
                0u64,
                |samples, idx| -> ControlFlow<Result<u64, OrthoImportError>, u64> {
                    if start_time.elapsed() > max_duration {
                        return ControlFlow::Break(Ok(samples));
                    }
                    let Ok(DecodingResult::U16(data)) = decoder.read_chunk(idx) else {
                        return ControlFlow::Continue(samples);
                    };
                    let color_type = match decoder.colortype() {
                        Ok(ct) => ct,
                        Err(err) => return ControlFlow::Break(Err(err.into())),
                    };
                    let added = accumulate_u16_chunk_histogram(
                        &data,
                        color_type_channels(color_type),
                        has_alpha,
                        nodata_u16,
                        &mut histogram,
                    );
                    let next_total = samples + added;
                    if next_total > 0 {
                        ControlFlow::Break(Ok(next_total))
                    } else {
                        ControlFlow::Continue(next_total)
                    }
                },
            );
        match fallback_scan {
            ControlFlow::Continue(samples) => samples,
            ControlFlow::Break(res) => res?,
        }
    };

    if total_samples == 0 {
        // Fallback: full-range
        return Ok((0.0, 65535.0, true));
    }

    let p05_target = (total_samples as f64 * 0.005).round() as u64;
    let p995_target = (total_samples as f64 * 0.995).round() as u64;

    let pct_scan = histogram.iter().enumerate().try_fold(
        (0u64, 0.0f64, 65535.0f64, false),
        |(cumulative, lo, hi, found_lo), (bin, &count)| {
            let next_cum = cumulative + count;
            let (next_lo, next_found_lo) = if !found_lo && next_cum >= p05_target {
                (bin as f64, true)
            } else {
                (lo, found_lo)
            };
            if next_cum >= p995_target {
                ControlFlow::Break((next_lo, bin as f64))
            } else {
                ControlFlow::Continue((next_cum, next_lo, hi, next_found_lo))
            }
        },
    );

    let (lo, hi) = match pct_scan {
        ControlFlow::Break(bounds) => bounds,
        ControlFlow::Continue((_, lo, hi, _)) => (lo, hi),
    };

    // Check whether the data is already full-range
    let is_full_range = lo <= 50.0 && hi >= 65400.0;

    Ok((lo, hi, is_full_range))
}

// ============================================================================
// 5. STREAMING TILE-ROW ASSEMBLY TO RESAMPLER
// ============================================================================

/// Processes all GeoTIFF image data and streams it into `StreamingResampler`.
///
/// For tiled images: assembles one full tile strip ($W \times TileHeight$) and feeds it
/// row-by-row into the resampler (Option i architecture choice).
/// For stripped images: reads each strip directly and feeds its rows.
#[allow(clippy::too_many_arguments)]
pub fn stream_geotiff_to_resampler<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    resampler: &mut StreamingResampler,
    u16_stretch: Option<(f64, f64)>,
    nodata_val: Option<f64>,
    is_min_is_white: bool,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let color_type = decoder.colortype()?;
    let is_16bit = matches!(
        color_type,
        ColorType::Gray(16)
            | ColorType::GrayA(16)
            | ColorType::RGB(16)
            | ColorType::RGBA(16)
            | ColorType::YCbCr(16)
    );

    let channels = match color_type {
        ColorType::Gray(_) => 1,
        ColorType::GrayA(_) => 2,
        ColorType::RGB(_) => 3,
        ColorType::RGBA(_) => 4,
        ColorType::YCbCr(_) => 3,
        _ => 3,
    };

    let target_channels = resampler.channels();
    let chunk_type = decoder.get_chunk_type();

    match chunk_type {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            let tiles_across = width.div_ceil(tw);
            let tiles_down = height.div_ceil(th);
            let width_usize = width as usize;

            (0..tiles_down).try_for_each(|tr| -> Result<(), OrthoImportError> {
                let actual_h = (height - tr * th).min(th);
                let actual_h_usize = actual_h as usize;

                if is_16bit {
                    let (lo, hi) = u16_stretch.unwrap_or((0.0, 65535.0));
                    // Technical reason for `let mut strip_buf`: single tile-row strip buffer populated in-place from multiple horizontal tiles.
                    let mut strip_buf = vec![0u16; width_usize * actual_h_usize * target_channels];

                    (0..tiles_across).for_each(|tc| {
                        let chunk_idx = tr * tiles_across + tc;
                        let tile_x = (tc * tw) as usize;

                        if let Ok(DecodingResult::U16(tile_data)) = decoder.read_chunk(chunk_idx) {
                            let (data_w, data_h) = decoder.chunk_data_dimensions(chunk_idx);
                            let valid_w = data_w.min(width.saturating_sub(tc * tw)) as usize;
                            let valid_h = data_h.min(actual_h) as usize;
                            let src_row_len = data_w as usize * channels;

                            if src_row_len > 0 && valid_w > 0 && valid_h > 0 {
                                strip_buf
                                    .chunks_exact_mut(width_usize * target_channels)
                                    .take(valid_h)
                                    .zip(tile_data.chunks_exact(src_row_len))
                                    .for_each(|(dst_row, src_row)| {
                                        dst_row[tile_x * target_channels..]
                                            .chunks_exact_mut(target_channels)
                                            .take(valid_w)
                                            .zip(src_row.chunks_exact(channels))
                                            .for_each(|(dst_px, src_px)| {
                                                blit_pixel_u16(
                                                    src_px,
                                                    dst_px,
                                                    channels,
                                                    target_channels,
                                                    nodata_val,
                                                    is_min_is_white,
                                                );
                                            });
                                    });
                            }
                        }
                    });

                    // Feed strip rows into the resampler
                    strip_buf
                        .chunks_exact(width_usize * target_channels)
                        .enumerate()
                        .try_for_each(|(y, row)| -> Result<(), OrthoImportError> {
                            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                                return Err(OrthoImportError::Dibatalkan);
                            }
                            let y_in = tr * th + y as u32;
                            resampler.push_row_u16(y_in, row, lo, hi, cancel_token)
                        })
                } else {
                    // Technical reason for `let mut strip_buf`: single tile-row strip buffer populated in-place from multiple horizontal tiles.
                    let mut strip_buf = vec![0u8; width_usize * actual_h_usize * target_channels];

                    (0..tiles_across).for_each(|tc| {
                        let chunk_idx = tr * tiles_across + tc;
                        let tile_x = (tc * tw) as usize;

                        if let Ok(DecodingResult::U8(tile_data)) = decoder.read_chunk(chunk_idx) {
                            let (data_w, data_h) = decoder.chunk_data_dimensions(chunk_idx);
                            let valid_w = data_w.min(width.saturating_sub(tc * tw)) as usize;
                            let valid_h = data_h.min(actual_h) as usize;
                            let src_row_len = data_w as usize * channels;

                            if src_row_len > 0 && valid_w > 0 && valid_h > 0 {
                                strip_buf
                                    .chunks_exact_mut(width_usize * target_channels)
                                    .take(valid_h)
                                    .zip(tile_data.chunks_exact(src_row_len))
                                    .for_each(|(dst_row, src_row)| {
                                        dst_row[tile_x * target_channels..]
                                            .chunks_exact_mut(target_channels)
                                            .take(valid_w)
                                            .zip(src_row.chunks_exact(channels))
                                            .for_each(|(dst_px, src_px)| {
                                                blit_pixel_u8(
                                                    src_px,
                                                    dst_px,
                                                    channels,
                                                    target_channels,
                                                    nodata_val,
                                                    is_min_is_white,
                                                );
                                            });
                                    });
                            }
                        }
                    });

                    // Feed strip rows into the resampler
                    strip_buf
                        .chunks_exact(width_usize * target_channels)
                        .enumerate()
                        .try_for_each(|(y, row)| -> Result<(), OrthoImportError> {
                            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                                return Err(OrthoImportError::Dibatalkan);
                            }
                            let y_in = tr * th + y as u32;
                            resampler.push_row_u8(y_in, row, cancel_token)
                        })
                }
            })?;
        }
        ChunkType::Strip => {
            let strip_count = decoder.strip_count().unwrap_or(1);
            let width_usize = width as usize;

            let _ = (0..strip_count).try_fold(
                0u32,
                |current_y, si| -> Result<u32, OrthoImportError> {
                    if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                        return Err(OrthoImportError::Dibatalkan);
                    }

                    let (data_w, data_h) = decoder.chunk_data_dimensions(si);
                    let valid_w = data_w.min(width) as usize;
                    let remaining_h =
                        (data_h as usize).min(height.saturating_sub(current_y) as usize);
                    let src_row_len = data_w as usize * channels;
                    if src_row_len == 0 || remaining_h == 0 {
                        return Ok(current_y);
                    }

                    if is_16bit {
                        let (lo, hi) = u16_stretch.unwrap_or((0.0, 65535.0));
                        let Ok(DecodingResult::U16(strip_data)) = decoder.read_chunk(si) else {
                            return Ok(current_y);
                        };
                        // Technical reason for `let mut row_buf`: single reusable row buffer per strip row to keep RAM O(1).
                        let mut row_buf = vec![0u16; width_usize * target_channels];

                        strip_data
                            .chunks_exact(src_row_len)
                            .take(remaining_h)
                            .try_fold(current_y, |y_abs, src_row| {
                                row_buf
                                    .chunks_exact_mut(target_channels)
                                    .take(valid_w)
                                    .zip(src_row.chunks_exact(channels))
                                    .for_each(|(dst_px, src_px)| {
                                        blit_pixel_u16(
                                            src_px,
                                            dst_px,
                                            channels,
                                            target_channels,
                                            nodata_val,
                                            is_min_is_white,
                                        );
                                    });
                                resampler.push_row_u16(y_abs, &row_buf, lo, hi, cancel_token)?;
                                Ok(y_abs + 1)
                            })
                    } else {
                        let Ok(DecodingResult::U8(strip_data)) = decoder.read_chunk(si) else {
                            return Ok(current_y);
                        };
                        // Technical reason for `let mut row_buf`: single reusable row buffer per strip row to keep RAM O(1).
                        let mut row_buf = vec![0u8; width_usize * target_channels];

                        strip_data
                            .chunks_exact(src_row_len)
                            .take(remaining_h)
                            .try_fold(current_y, |y_abs, src_row| {
                                row_buf
                                    .chunks_exact_mut(target_channels)
                                    .take(valid_w)
                                    .zip(src_row.chunks_exact(channels))
                                    .for_each(|(dst_px, src_px)| {
                                        blit_pixel_u8(
                                            src_px,
                                            dst_px,
                                            channels,
                                            target_channels,
                                            nodata_val,
                                            is_min_is_white,
                                        );
                                    });
                                resampler.push_row_u8(y_abs, &row_buf, cancel_token)?;
                                Ok(y_abs + 1)
                            })
                    }
                },
            )?;
        }
    }

    Ok(())
}

/// Blits and normalizes an 8-bit source pixel into the destination buffer with nodata handling.
fn blit_pixel_u8(
    src: &[u8],
    dst: &mut [u8],
    src_ch: usize,
    dst_ch: usize,
    nodata_val: Option<f64>,
    is_min_is_white: bool,
) {
    let src_g = if is_min_is_white && src_ch == 1 {
        255 - src[0]
    } else {
        src[0]
    };

    let is_nodata = if let Some(nd) = nodata_val {
        let nd_u8 = nd.round() as u8;
        if src_ch >= 3 {
            if nd_u8 == 0 {
                src[0] <= 2 && src[1] <= 2 && src[2] <= 2
            } else {
                src[0] == nd_u8 && src[1] == nd_u8 && src[2] == nd_u8
            }
        } else if nd_u8 == 0 {
            src_g <= 2
        } else {
            src_g == nd_u8
        }
    } else {
        false
    };

    if dst_ch == 4 {
        // Output RGBA
        if is_nodata {
            dst[0] = 0;
            dst[1] = 0;
            dst[2] = 0;
            dst[3] = 0;
        } else if src_ch >= 4 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = src[3];
        } else if src_ch >= 3 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = 255;
        } else {
            // Grayscale
            dst[0] = src_g;
            dst[1] = src_g;
            dst[2] = src_g;
            dst[3] = 255;
        }
    } else if dst_ch == 3 {
        // Output RGB
        if src_ch >= 3 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
        } else {
            dst[0] = src_g;
            dst[1] = src_g;
            dst[2] = src_g;
        }
    }
}

/// Blits and normalizes a 16-bit source pixel into the destination buffer with nodata handling.
fn blit_pixel_u16(
    src: &[u16],
    dst: &mut [u16],
    src_ch: usize,
    dst_ch: usize,
    nodata_val: Option<f64>,
    is_min_is_white: bool,
) {
    let src_g = if is_min_is_white && src_ch == 1 {
        65535 - src[0]
    } else {
        src[0]
    };

    let is_nodata = if let Some(nd) = nodata_val {
        let nd_u16 = nd.round() as u16;
        if src_ch >= 3 {
            if nd_u16 == 0 {
                src[0] <= 500 && src[1] <= 500 && src[2] <= 500
            } else {
                src[0] == nd_u16 && src[1] == nd_u16 && src[2] == nd_u16
            }
        } else if nd_u16 == 0 {
            src_g <= 500
        } else {
            src_g == nd_u16
        }
    } else {
        false
    };

    if dst_ch == 4 {
        // Output RGBA
        if is_nodata {
            dst[0] = 0;
            dst[1] = 0;
            dst[2] = 0;
            dst[3] = 0;
        } else if src_ch >= 4 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = src[3];
        } else if src_ch >= 3 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = 65535;
        } else {
            dst[0] = src_g;
            dst[1] = src_g;
            dst[2] = src_g;
            dst[3] = 65535;
        }
    } else if dst_ch == 3 {
        // Output RGB
        if src_ch >= 3 {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
        } else {
            dst[0] = src_g;
            dst[1] = src_g;
            dst[2] = src_g;
        }
    }
}

// ============================================================================
// 6. INTERNAL PYRAMID DETECTION (OVERVIEW IFD)
// ============================================================================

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

    // Reset cursor back to the first IFD (index 0) if no overview is used
    let _ = decoder.seek_to_image(0);

    Ok(best_ifd)
}
