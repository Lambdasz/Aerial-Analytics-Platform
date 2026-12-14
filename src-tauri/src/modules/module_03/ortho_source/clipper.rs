//! Georeferenced Raster Clipper & Tiled Slicing Engine (Module 3).
//!
//! Provides pure geospatial clipping calculations from WGS84 polygon coordinates
//! to orthomosaic raster pixel bounds, along with tiled slicing
//! to ensure constant O(1) memory usage and prevent OOM (*Out Of Memory*).

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageBuffer, Rgb, Rgba};
use tiff::decoder::{ChunkType, Decoder, DecodingResult, Limits};
use tiff::tags::Tag;
use tiff::ColorType;

pub use super::clipper_struct::{AoiOrthoClipResult, ClipperError, PixelBBox, SliceWindow};
use super::store::get_images_dir;
use super::types::StoredImageMetadata;
use crate::modules::module_03::db_io::MapStore;

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

/// Pure: Converts WGS84 polygon coordinates `[[lon, lat], ...]` into raster pixel bounds.
///
/// **Pre-condition**:
/// - `bounds` is `[[south, west], [north, east]]` with `south < north` and `west < east`.
/// - `img_w > 0` and `img_h > 0`.
/// - `polygon_coords` has at least 3 coordinates.
///
/// **Post-condition**:
/// - Returns a `PixelBBox` where `min_col < max_col` and `min_row < max_row`,
///   clamped to `[0, img_w]` and `[0, img_h]`.
/// - Returns `Err(ClipperError::OutOfBounds)` if the polygon does not intersect the raster at all.
pub fn polygon_to_pixel_bbox(
    polygon_coords: &[[f64; 2]],
    bounds: [[f64; 2]; 2],
    img_w: u32,
    img_h: u32,
    padding: u32,
) -> Result<PixelBBox, ClipperError> {
    if polygon_coords.len() < 3 {
        return Err(ClipperError::InvalidGeometry(
            "Polygon requires at least 3 coordinate positions".to_string(),
        ));
    }
    if img_w == 0 || img_h == 0 {
        return Err(ClipperError::InvalidGeometry(
            "Invalid image dimensions (0 pixels)".to_string(),
        ));
    }

    let south = bounds[0][0];
    let west = bounds[0][1];
    let north = bounds[1][0];
    let east = bounds[1][1];

    if south >= north || west >= east {
        return Err(ClipperError::InvalidGeometry(
            "Invalid raster coordinate bounds (south >= north or west >= east)".to_string(),
        ));
    }

    let (poly_min_lon, poly_max_lon, poly_min_lat, poly_max_lat) = polygon_coords.iter().fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(min_lon, max_lon, min_lat, max_lat), &[lon, lat]| {
            (
                min_lon.min(lon),
                max_lon.max(lon),
                min_lat.min(lat),
                max_lat.max(lat),
            )
        },
    );

    // Fast-fail: check spatial intersection (AABB overlap)
    if poly_max_lon < west || poly_min_lon > east || poly_max_lat < south || poly_min_lat > north {
        return Err(ClipperError::OutOfBounds);
    }

    // Clamp to the raster extent
    let clamped_min_lon = poly_min_lon.max(west);
    let clamped_max_lon = poly_max_lon.min(east);
    let clamped_min_lat = poly_min_lat.max(south);
    let clamped_max_lat = poly_max_lat.min(north);

    let span_lon = east - west;
    let span_lat = north - south;

    // Project coordinates to pixels
    // Columns: west (0) to east (img_w)
    // Rows: north (0) to south (img_h)
    let raw_col_min = ((clamped_min_lon - west) / span_lon) * img_w as f64;
    let raw_col_max = ((clamped_max_lon - west) / span_lon) * img_w as f64;
    let raw_row_min = ((north - clamped_max_lat) / span_lat) * img_h as f64;
    let raw_row_max = ((north - clamped_min_lat) / span_lat) * img_h as f64;

    const EPSILON: f64 = 1e-7;
    let pad = padding as f64;
    let col_min = ((raw_col_min + EPSILON) - pad).floor().max(0.0) as u32;
    let col_max = (((raw_col_max - EPSILON) + pad).ceil() as u32).min(img_w);
    let row_min = ((raw_row_min + EPSILON) - pad).floor().max(0.0) as u32;
    let row_max = (((raw_row_max - EPSILON) + pad).ceil() as u32).min(img_h);

    if col_min >= col_max || row_min >= row_max {
        return Err(ClipperError::OutOfBounds);
    }

    Ok(PixelBBox {
        min_col: col_min,
        min_row: row_min,
        max_col: col_max,
        max_row: row_max,
    })
}

/// Pure: Converts a [`PixelBBox`] back to WGS84 `[min_lon, min_lat, max_lon, max_lat]`.
pub fn pixel_bbox_to_wgs84_bounds(
    bbox: &PixelBBox,
    ortho_bounds: [[f64; 2]; 2],
    img_w: u32,
    img_h: u32,
) -> [f64; 4] {
    let south = ortho_bounds[0][0];
    let west = ortho_bounds[0][1];
    let north = ortho_bounds[1][0];
    let east = ortho_bounds[1][1];

    let w = img_w.max(1) as f64;
    let h = img_h.max(1) as f64;

    let min_lon = west + (bbox.min_col as f64 / w) * (east - west);
    let max_lon = west + (bbox.max_col as f64 / w) * (east - west);
    let max_lat = north - (bbox.min_row as f64 / h) * (north - south);
    let min_lat = north - (bbox.max_row as f64 / h) * (north - south);

    [min_lon, min_lat, max_lon, max_lat]
}

/// Pure: Estimates Ground Sampling Distance (meters/pixel) from WGS84 bounds and clip dimensions.
pub fn compute_clip_gsd_m(bounds: [f64; 4], width: u32, height: u32) -> f64 {
    let pixels = (width as f64) * (height as f64);
    if pixels <= 0.0 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return 0.0;
    }
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    (width_m * height_m / pixels).max(0.0).sqrt()
}

/// Pure: Determines target dimensions with proportional downscaling if `max_dimension` is exceeded.
pub fn bounded_dimensions(width: u32, height: u32, max_dimension: u32) -> (u32, u32, bool) {
    if max_dimension == 0 || (width <= max_dimension && height <= max_dimension) {
        return (width, height, false);
    }
    let scale = max_dimension as f64 / width.max(height) as f64;
    let new_w = ((width as f64 * scale).round() as u32).max(1);
    let new_h = ((height as f64 * scale).round() as u32).max(1);
    (new_w, new_h, true)
}

/// Pure: Sanitizes an AOI ID so it is safe to use in staging filenames.
fn sanitize_clip_token(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "aoi".to_string()
    } else {
        cleaned
    }
}

/// Pure: Splits a pixel bounding box into fixed-size slice tiles.
///
/// **Slicing Rules**:
/// - If width $\le 2048$ AND height $\le 2048$, return **1 single slice** (no slicing).
/// - If dimensions exceed the threshold, split into a tile grid of size `chunk_size`
///   (default 1024) with overlap `overlap` (default 32).
pub fn calculate_slices(bbox: &PixelBBox, chunk_size: u32, overlap: u32) -> Vec<SliceWindow> {
    let w = bbox.width();
    let h = bbox.height();

    // Fast-path: if the area is within the safe single-image tolerance (<= 2048x2048)
    if w <= 2048 && h <= 2048 {
        return vec![SliceWindow {
            slice_index: 0,
            total_slices: 1,
            col_offset: bbox.min_col,
            row_offset: bbox.min_row,
            width: w,
            height: h,
        }];
    }

    let chunk = if chunk_size == 0 { 1024 } else { chunk_size };
    let step = if chunk > overlap {
        chunk - overlap
    } else {
        chunk
    };

    let axis_slices = |start: u32, end: u32| -> Vec<(u32, u32)> {
        std::iter::successors(Some(start), move |&pos| {
            let len = chunk.min(end - pos);
            (pos + len < end).then_some(pos + step)
        })
        .take_while(move |&pos| pos < end)
        .map(move |pos| (pos, chunk.min(end - pos)))
        .collect()
    };

    let rows = axis_slices(bbox.min_row, bbox.max_row);
    let cols = axis_slices(bbox.min_col, bbox.max_col);
    let total = rows.len() * cols.len();

    rows.into_iter()
        .flat_map(|(row_offset, height)| {
            cols.iter()
                .map(move |&(col_offset, width)| (row_offset, height, col_offset, width))
        })
        .enumerate()
        .map(
            |(slice_index, (row_offset, height, col_offset, width))| SliceWindow {
                slice_index,
                total_slices: total,
                col_offset,
                row_offset,
                width,
                height,
            },
        )
        .collect()
}

// ============================================================================
// 2. IMPERATIVE SHELL (File I/O, Native TIFF Chunk Decoding, Fallback)
// ============================================================================

/// Pure: Checks whether a path has a TIFF file extension (`.tif` or `.tiff`).
fn is_tiff_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff"))
}

/// Pure: Maps supported 8-bit TIFF color types to `(src_channels, dst_channels)`.
///
/// JPEG-compressed `YCbCr(8)` (TIFF compression tag `7`) is decoded directly to 3-channel
/// RGB8 bytes by the `tiff` crate, matching `geotiff_reader_io.rs`. Unsupported layouts
/// (e.g. 16-bit, CMYK, non-JPEG YCbCr) return an error so callers fall back to `display.png`.
fn tiff_direct_crop_channels(
    color_type: ColorType,
    compression: Option<u64>,
) -> Result<(usize, usize), ClipperError> {
    match color_type {
        ColorType::Gray(8) => Ok((1, 3)),
        ColorType::GrayA(8) => Ok((2, 4)),
        ColorType::RGB(8) => Ok((3, 3)),
        ColorType::RGBA(8) => Ok((4, 4)),
        ColorType::YCbCr(8) => {
            if compression == Some(7) {
                Ok((3, 3))
            } else {
                Err(ClipperError::ImageError(
                    "Unsupported non-JPEG YCbCr(8) TIFF compression for direct clipping"
                        .to_string(),
                ))
            }
        }
        other => Err(ClipperError::ImageError(format!(
            "Unsupported TIFF color type for direct clipping: {other:?}"
        ))),
    }
}

/// Pure: Copies the overlapping pixels between a decoded 8-bit TIFF chunk and `window`
/// into the output crop buffer without allocating extra buffers or using imperative loops.
#[allow(clippy::too_many_arguments)]
fn blit_chunk_overlap_u8(
    src: &[u8],
    src_stride_px: usize,
    src_channels: usize,
    chunk_origin: (u32, u32),
    chunk_valid_dims: (u32, u32),
    dst: &mut [u8],
    dst_channels: usize,
    window: &SliceWindow,
) {
    let win_x1 = window.col_offset.saturating_add(window.width);
    let win_y1 = window.row_offset.saturating_add(window.height);
    let chunk_x1 = chunk_origin.0.saturating_add(chunk_valid_dims.0);
    let chunk_y1 = chunk_origin.1.saturating_add(chunk_valid_dims.1);

    let ix0 = window.col_offset.max(chunk_origin.0);
    let iy0 = window.row_offset.max(chunk_origin.1);
    let ix1 = win_x1.min(chunk_x1);
    let iy1 = win_y1.min(chunk_y1);

    if ix0 >= ix1 || iy0 >= iy1 || src_stride_px == 0 {
        return;
    }

    let copy_w = (ix1 - ix0) as usize;
    let copy_h = (iy1 - iy0) as usize;
    let src_x0 = (ix0 - chunk_origin.0) as usize;
    let src_y0 = (iy0 - chunk_origin.1) as usize;
    let dst_x0 = (ix0 - window.col_offset) as usize;
    let dst_y0 = (iy0 - window.row_offset) as usize;

    let src_row_bytes = src_stride_px * src_channels;
    let dst_row_bytes = window.width as usize * dst_channels;

    dst.chunks_exact_mut(dst_row_bytes)
        .skip(dst_y0)
        .take(copy_h)
        .zip(src.chunks_exact(src_row_bytes).skip(src_y0).take(copy_h))
        .for_each(|(dst_row, src_row)| {
            dst_row[dst_x0 * dst_channels..]
                .chunks_exact_mut(dst_channels)
                .take(copy_w)
                .zip(
                    src_row[src_x0 * src_channels..]
                        .chunks_exact(src_channels)
                        .take(copy_w),
                )
                .for_each(|(dst_px, src_px)| match (src_channels, dst_channels) {
                    (3, 3) | (4, 4) => dst_px.copy_from_slice(src_px),
                    (1, 3) => dst_px.fill(src_px[0]),
                    (2, 4) => {
                        dst_px[0..3].fill(src_px[0]);
                        dst_px[3] = src_px[1];
                    }
                    _ => {}
                });
        });
}

/// Decodes only the TIFF tiles/strips intersecting `window` via `tiff::Decoder`, supporting
/// JPEG-compressed `YCbCr(8)` as well as 8-bit RGB/RGBA/Gray/GrayA at full resolution
/// while keeping memory usage proportional to the crop area instead of the full raster.
fn crop_tiff_region_to_dynamic_image(
    source_path: &Path,
    window: &SliceWindow,
) -> Result<DynamicImage, ClipperError> {
    if window.width == 0 || window.height == 0 {
        return Err(ClipperError::OutOfBounds);
    }

    let file = File::open(source_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open TIFF source: {e}")))?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to read tags and chunks.
    let mut decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| ClipperError::ImageError(format!("Failed to initialize TIFF decoder: {e}")))?
        .with_limits(Limits::unlimited());

    if let Ok(planar) = decoder.get_tag_u64(Tag::PlanarConfiguration) {
        if planar == 2 {
            return Err(ClipperError::ImageError(
                "Planar TIFF layout is not supported for direct clipping".to_string(),
            ));
        }
    }

    let (img_w, img_h) = decoder
        .dimensions()
        .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF dimensions: {e}")))?;
    if window.col_offset.saturating_add(window.width) > img_w
        || window.row_offset.saturating_add(window.height) > img_h
    {
        return Err(ClipperError::OutOfBounds);
    }

    let color_type = decoder
        .colortype()
        .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF color type: {e}")))?;
    let compression = decoder.get_tag_u64(Tag::Compression).ok();
    let (src_channels, dst_channels) = tiff_direct_crop_channels(color_type, compression)?;

    let total_bytes = (window.width as usize)
        .checked_mul(window.height as usize)
        .and_then(|px| px.checked_mul(dst_channels))
        .ok_or_else(|| ClipperError::ImageError("Crop buffer size overflow".to_string()))?;
    // Technical reason for `let mut crop_buf`: output crop pixel buffer filled in-place from intersecting TIFF chunks.
    let mut crop_buf = vec![0u8; total_bytes];

    match decoder.get_chunk_type() {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            if tw == 0 || th == 0 {
                return Err(ClipperError::ImageError(
                    "Invalid TIFF tile dimensions (0)".to_string(),
                ));
            }
            let tiles_across = img_w.div_ceil(tw);
            let first_tc = window.col_offset / tw;
            let last_tc = (window.col_offset + window.width - 1) / tw;
            let first_tr = window.row_offset / th;
            let last_tr = (window.row_offset + window.height - 1) / th;

            (first_tr..=last_tr).try_for_each(|tr| {
                (first_tc..=last_tc).try_for_each(|tc| {
                    let chunk_idx = tr * tiles_across + tc;
                    let (data_w, data_h) = decoder.chunk_data_dimensions(chunk_idx);
                    let valid_w = data_w.min(img_w.saturating_sub(tc * tw));
                    let valid_h = data_h.min(img_h.saturating_sub(tr * th));
                    match decoder.read_chunk(chunk_idx) {
                        Ok(DecodingResult::U8(tile_data)) => {
                            blit_chunk_overlap_u8(
                                &tile_data,
                                data_w as usize,
                                src_channels,
                                (tc * tw, tr * th),
                                (valid_w, valid_h),
                                &mut crop_buf,
                                dst_channels,
                                window,
                            );
                            Ok(())
                        }
                        Ok(_) => Err(ClipperError::ImageError(
                            "Unexpected non-8-bit TIFF tile payload".to_string(),
                        )),
                        Err(e) => Err(ClipperError::ImageError(format!(
                            "Failed to decode TIFF tile {chunk_idx}: {e}"
                        ))),
                    }
                })
            })?;
        }
        ChunkType::Strip => {
            let (_, sh) = decoder.chunk_dimensions();
            if sh == 0 {
                return Err(ClipperError::ImageError(
                    "Invalid TIFF strip height (0)".to_string(),
                ));
            }
            let strip_count = decoder.strip_count().map_err(|e| {
                ClipperError::ImageError(format!("Failed to read TIFF strip count: {e}"))
            })?;
            if strip_count == 0 {
                return Err(ClipperError::ImageError(
                    "TIFF image contains zero strips".to_string(),
                ));
            }
            let first_si = (window.row_offset / sh).min(strip_count - 1);
            let last_si = ((window.row_offset + window.height - 1) / sh).min(strip_count - 1);

            (first_si..=last_si).try_for_each(|si| {
                let (data_w, data_h) = decoder.chunk_data_dimensions(si);
                let strip_y = si * sh;
                let valid_w = data_w.min(img_w);
                let valid_h = data_h.min(img_h.saturating_sub(strip_y));
                match decoder.read_chunk(si) {
                    Ok(DecodingResult::U8(strip_data)) => {
                        blit_chunk_overlap_u8(
                            &strip_data,
                            data_w as usize,
                            src_channels,
                            (0, strip_y),
                            (valid_w, valid_h),
                            &mut crop_buf,
                            dst_channels,
                            window,
                        );
                        Ok(())
                    }
                    Ok(_) => Err(ClipperError::ImageError(
                        "Unexpected non-8-bit TIFF strip payload".to_string(),
                    )),
                    Err(e) => Err(ClipperError::ImageError(format!(
                        "Failed to decode TIFF strip {si}: {e}"
                    ))),
                }
            })?;
        }
    }

    match dst_channels {
        3 => ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(window.width, window.height, crop_buf)
            .map(DynamicImage::ImageRgb8)
            .ok_or_else(|| {
                ClipperError::ImageError("Failed to construct cropped RGB8 image".to_string())
            }),
        4 => ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(window.width, window.height, crop_buf)
            .map(DynamicImage::ImageRgba8)
            .ok_or_else(|| {
                ClipperError::ImageError("Failed to construct cropped RGBA8 image".to_string())
            }),
        _ => Err(ClipperError::ImageError(
            "Unsupported crop channel layout".to_string(),
        )),
    }
}

/// Decodes a cropped sub-image region from TIFF (chunk-level native decoder, supporting
/// `YCbCr(8)`) or PNG/JPEG (`image::open`).
fn decode_cropped_region(
    source_img_path: &Path,
    window: &SliceWindow,
) -> Result<DynamicImage, ClipperError> {
    if is_tiff_path(source_img_path) {
        match crop_tiff_region_to_dynamic_image(source_img_path, window) {
            Ok(img) => return Ok(img),
            Err(tiff_err) => {
                // Retry once via `image::open` for non-8-bit standard TIFFs that `image` handles
                // directly; if both fail, surface the native TIFF error so higher-level callers
                // can fall back to `display.png` / `display.jpg`.
                if let Ok(img) = image::open(source_img_path) {
                    return Ok(img.crop_imm(
                        window.col_offset,
                        window.row_offset,
                        window.width,
                        window.height,
                    ));
                }
                return Err(tiff_err);
            }
        }
    }

    let img = image::open(source_img_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open source image: {e}")))?;
    Ok(img.crop_imm(
        window.col_offset,
        window.row_offset,
        window.width,
        window.height,
    ))
}

/// Reads raster pixel dimensions without failing on `YCbCr(8)` TIFF headers.
fn read_source_dimensions(path: &Path) -> Result<(u32, u32), ClipperError> {
    if is_tiff_path(path) {
        let file = File::open(path)
            .map_err(|e| ClipperError::ImageError(format!("Failed to open TIFF header: {e}")))?;
        // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to read IFD dimensions.
        let mut decoder = Decoder::new(BufReader::new(file))
            .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF header: {e}")))?;
        return decoder
            .dimensions()
            .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF dimensions: {e}")));
    }
    image::image_dimensions(path).map_err(|e| ClipperError::ImageError(e.to_string()))
}

/// Crops a sub-image region from the source image file and saves it as a PNG.
pub fn crop_raster_region(
    source_img_path: &Path,
    window: &SliceWindow,
    output_path: &Path,
) -> Result<(), ClipperError> {
    let cropped = decode_cropped_region(source_img_path, window)?;

    cropped
        .save(output_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to save clipped image: {e}")))?;

    Ok(())
}

/// Generates cropped image slices for a single Plot from the orthomosaic directory.
///
/// Clips the orthomosaic by the plot polygon into one or more PNG files in `staging_dir`.
///
/// **Source File Strategy**:
/// - Coordinate and dimension metadata is read from the SQLite `ortho_image` table.
/// - Prioritizes `original.tif` via chunk-level `tiff::Decoder` (supporting `YCbCr(8)`),
///   then automatically falls back to `display.png` or `display.jpg` with each candidate's
///   own pixel dimensions so geographic alignment stays exact.
pub fn clip_orthomosaic_for_plot(
    store: &MapStore,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    let sources = resolve_ortho_sources_image(store, ortho_id)?;
    clip_sources_for_plot(&sources, polygon_coords, staging_dir, plot_id)
}

#[cfg(test)]
pub(crate) fn clip_orthomosaic_for_plot_with_conn(
    conn: &mut diesel::sqlite::SqliteConnection,
    images_dir: &Path,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    let sources = resolve_ortho_sources_with_conn(conn, images_dir, ortho_id)?;
    clip_sources_for_plot(&sources, polygon_coords, staging_dir, plot_id)
}

fn clip_sources_for_plot(
    sources: &[ResolvedOrthoSource],
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    fs::create_dir_all(staging_dir)?;

    let attempt = sources
        .iter()
        .try_fold(None::<ClipperError>, |_last_err, source| {
            let bbox = match polygon_to_pixel_bbox(
                polygon_coords,
                source.bounds,
                source.width,
                source.height,
                10,
            ) {
                Ok(b) => b,
                Err(err) => return std::ops::ControlFlow::Break(Err(err)),
            };
            let slices = calculate_slices(&bbox, 1024, 32);

            let slice_paths: Result<Vec<PathBuf>, ClipperError> = slices
                .iter()
                .map(|slice| {
                    let slice_filename = format!(
                        "clip_{}_slice_{}_of_{}.png",
                        plot_id,
                        slice.slice_index + 1,
                        slice.total_slices
                    );
                    let out_path = staging_dir.join(slice_filename);
                    crop_raster_region(&source.path, slice, &out_path)?;
                    Ok(out_path)
                })
                .collect();

            match slice_paths {
                Ok(paths) => std::ops::ControlFlow::Break(Ok(paths)),
                Err(err @ ClipperError::ImageError(_)) => {
                    eprintln!(
                        "[WARN] Plot clipper failed on '{}' ({err}); trying next fallback candidate.",
                        source.path.display()
                    );
                    std::ops::ControlFlow::Continue(Some(err))
                }
                Err(err) => std::ops::ControlFlow::Break(Err(err)),
            }
        });

    match attempt {
        std::ops::ControlFlow::Break(result) => result,
        std::ops::ControlFlow::Continue(Some(last_err)) => Err(last_err),
        std::ops::ControlFlow::Continue(None) => Err(ClipperError::ImageError(
            "No readable orthomosaic image candidate found".to_string(),
        )),
    }
}

pub(super) struct ResolvedOrthoSource {
    pub(super) path: PathBuf,
    pub(super) bounds: [[f64; 2]; 2],
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Resolves all existing binary source candidates in priority order (`original.tif`,
/// `display.png`, `display.jpg`), pairing each file with its own pixel dimensions.
pub(super) fn resolve_ortho_sources_from_meta(
    target_dir: &Path,
    meta: &StoredImageMetadata,
) -> Result<Vec<ResolvedOrthoSource>, ClipperError> {
    let bounds = meta.bounds.ok_or(ClipperError::MissingBounds)?;

    let candidates: [(&str, Option<[u32; 2]>); 3] = [
        ("original.tif", meta.dimensions),
        ("display.png", meta.display_dimensions),
        ("display.jpg", meta.display_dimensions),
    ];

    let resolved: Vec<ResolvedOrthoSource> = candidates
        .into_iter()
        .map(|(name, dims)| (target_dir.join(name), dims))
        .filter(|(path, _)| path.is_file())
        .filter_map(|(path, cached_dims)| {
            let (width, height) = match cached_dims {
                Some([w, h]) if w > 0 && h > 0 => (w, h),
                _ => match read_source_dimensions(&path) {
                    Ok(dims) => dims,
                    Err(err) => {
                        eprintln!(
                            "[WARN] Skipping unreadable ortho candidate '{}' ({err}).",
                            path.display()
                        );
                        return None;
                    }
                },
            };
            Some(ResolvedOrthoSource {
                path,
                bounds,
                width,
                height,
            })
        })
        .collect();

    if resolved.is_empty() {
        return Err(ClipperError::ImageError(
            "No orthomosaic image file found (original.tif or display.png)".to_string(),
        ));
    }

    Ok(resolved)
}

/// Loads ordered source candidates from an explicit SQLite connection and binary directory.
fn resolve_ortho_sources_with_conn(
    conn: &mut diesel::sqlite::SqliteConnection,
    images_dir: &Path,
    ortho_id: &str,
) -> Result<Vec<ResolvedOrthoSource>, ClipperError> {
    let target_dir = images_dir.join(ortho_id);
    if !target_dir.is_dir() {
        return Err(ClipperError::OrthoNotFound(ortho_id.to_string()));
    }
    let meta = super::ortho_storage_io::get_ortho_image_with_conn(conn, images_dir, ortho_id)
        .map_err(|_| ClipperError::MissingBounds)?;
    resolve_ortho_sources_from_meta(&target_dir, &meta)
}

/// Loads ordered source candidates from SQLite (`ortho_image`) via [`MapStore`].
fn resolve_ortho_sources_image(
    store: &MapStore,
    ortho_id: &str,
) -> Result<Vec<ResolvedOrthoSource>, ClipperError> {
    let images_dir = get_images_dir();
    store
        .with_connection(|conn| Ok(resolve_ortho_sources_with_conn(conn, &images_dir, ortho_id)))
        .map_err(|e| ClipperError::ImageError(e.to_string()))?
}

/// Clips a single PNG sub-image from an orthomosaic using an explicit SQLite connection and binary directory.
///
/// Dedicated to isolated end-to-end tests (in-memory SQLite + tempdir) without touching global state.
#[cfg(test)]
pub(crate) fn clip_orthomosaic_for_aoi_with_conn(
    conn: &mut diesel::sqlite::SqliteConnection,
    images_dir: &Path,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let sources = resolve_ortho_sources_with_conn(conn, images_dir, ortho_id)?;
    clip_sources_for_aoi(&sources, polygon_coords, staging_dir, aoi_id, max_dimension)
}

/// Clips a single PNG sub-image from an orthomosaic matching the AOI polygon bounding box.
///
/// Tries `original.tif` first via chunk-level `tiff::Decoder` (supporting `YCbCr(8)`),
/// automatically falling back to `display.png` / `display.jpg` with each candidate's own
/// pixel dimensions if decoding fails. If the clipped size exceeds `max_dimension`
/// (default 2048 px), the sub-image is proportionally downscaled so `single_image` plugins
/// can process it safely without OOM while returning accurate WGS84 bounds and GSD.
pub fn clip_orthomosaic_for_aoi_single(
    store: &MapStore,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let sources = resolve_ortho_sources_image(store, ortho_id)?;
    clip_sources_for_aoi(&sources, polygon_coords, staging_dir, aoi_id, max_dimension)
}

fn clip_sources_for_aoi(
    sources: &[ResolvedOrthoSource],
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let attempt = sources
        .iter()
        .try_fold(None::<ClipperError>, |_last_err, source| {
            match clip_resolved_source_for_aoi(
                source,
                polygon_coords,
                staging_dir,
                aoi_id,
                max_dimension,
            ) {
                Ok(result) => std::ops::ControlFlow::Break(Ok(result)),
                Err(err @ ClipperError::ImageError(_)) => {
                    eprintln!(
                        "[WARN] AOI clipper failed on '{}' ({err}); trying next fallback candidate.",
                        source.path.display()
                    );
                    std::ops::ControlFlow::Continue(Some(err))
                }
                Err(err) => std::ops::ControlFlow::Break(Err(err)),
            }
        });

    match attempt {
        std::ops::ControlFlow::Break(result) => result,
        std::ops::ControlFlow::Continue(Some(last_err)) => Err(last_err),
        std::ops::ControlFlow::Continue(None) => Err(ClipperError::ImageError(
            "No readable orthomosaic image candidate found".to_string(),
        )),
    }
}

fn clip_resolved_source_for_aoi(
    source: &ResolvedOrthoSource,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let bbox = polygon_to_pixel_bbox(
        polygon_coords,
        source.bounds,
        source.width,
        source.height,
        10,
    )?;
    let clipped_bounds =
        pixel_bbox_to_wgs84_bounds(&bbox, source.bounds, source.width, source.height);

    let window = SliceWindow {
        slice_index: 0,
        total_slices: 1,
        col_offset: bbox.min_col,
        row_offset: bbox.min_row,
        width: bbox.width(),
        height: bbox.height(),
    };
    let cropped = decode_cropped_region(&source.path, &window)?;

    let (target_w, target_h, was_downscaled) =
        bounded_dimensions(cropped.width(), cropped.height(), max_dimension);
    let final_img = if was_downscaled {
        cropped.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle)
    } else {
        cropped
    };

    fs::create_dir_all(staging_dir)?;
    let stamp = chrono::Utc::now().timestamp_millis();
    let filename = format!("aoi_clip_{}_{}.png", sanitize_clip_token(aoi_id), stamp);
    let out_path = staging_dir.join(filename);
    final_img
        .save(&out_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to save AOI clip: {e}")))?;

    let gsd_m = compute_clip_gsd_m(clipped_bounds, target_w, target_h);
    let center_lon = (clipped_bounds[0] + clipped_bounds[2]) / 2.0;
    let center_lat = (clipped_bounds[1] + clipped_bounds[3]) / 2.0;

    Ok(AoiOrthoClipResult {
        clipped_image_path: out_path.to_string_lossy().to_string(),
        mime_type: "image/png".to_string(),
        bounds: clipped_bounds,
        width: target_w,
        height: target_h,
        gsd_m,
        center_lat,
        center_lon,
        was_downscaled,
    })
}
