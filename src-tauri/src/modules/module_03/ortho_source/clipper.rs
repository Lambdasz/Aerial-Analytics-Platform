//! Georeferenced Raster Clipper & Tiled Slicing Engine (Module 3).
//!
//! Provides pure geospatial clipping calculations from WGS84 polygon coordinates
//! to orthomosaic raster pixel bounds, along with tiled slicing
//! to ensure constant O(1) memory usage and prevent OOM (*Out Of Memory*).

use std::fs;
use std::path::{Path, PathBuf};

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
// 2. IMPERATIVE SHELL (File I/O, Image Decoding, Slicing Execution)
// ============================================================================

/// Crops a sub-image region from the source image file and saves it as a PNG.
pub fn crop_raster_region(
    source_img_path: &Path,
    window: &SliceWindow,
    output_path: &Path,
) -> Result<(), ClipperError> {
    let img = image::open(source_img_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open source image: {}", e)))?;

    let cropped = img.crop_imm(
        window.col_offset,
        window.row_offset,
        window.width,
        window.height,
    );

    cropped
        .save(output_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to save clipped image: {}", e)))?;

    Ok(())
}

/// Generates cropped image slices for a single Plot from the orthomosaic directory.
///
/// Clips the orthomosaic by the plot polygon into one or more PNG files in `staging_dir`.
///
/// **Source File Strategy**:
/// - Coordinate and dimension metadata is read from the SQLite `ortho_image` table.
/// - Prioritizes `original.tif` if present on disk, then falls back to `display.png` or `display.jpg`.
pub fn clip_orthomosaic_for_plot(
    store: &MapStore,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    let source = resolve_ortho_source_image(store, ortho_id)?;
    let bbox = polygon_to_pixel_bbox(
        polygon_coords,
        source.bounds,
        source.width,
        source.height,
        10,
    )?;
    let slices = calculate_slices(&bbox, 1024, 32);

    fs::create_dir_all(staging_dir)?;

    slices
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
        .collect()
}

pub(super) struct ResolvedOrthoSource {
    pub(super) path: PathBuf,
    pub(super) bounds: [[f64; 2]; 2],
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Loads the best binary source file and raster dimensions using SQLite `ortho_image` metadata.
pub(super) fn resolve_ortho_source_from_meta(
    target_dir: &Path,
    meta: &StoredImageMetadata,
) -> Result<ResolvedOrthoSource, ClipperError> {
    let bounds = meta.bounds.ok_or(ClipperError::MissingBounds)?;

    let candidates: [(&str, Option<[u32; 2]>); 3] = [
        ("original.tif", meta.dimensions),
        ("display.png", meta.display_dimensions),
        ("display.jpg", meta.display_dimensions),
    ];

    let (path, cached_dims) = candidates
        .into_iter()
        .map(|(name, dims)| (target_dir.join(name), dims))
        .find(|(path, _)| path.is_file())
        .ok_or_else(|| {
            ClipperError::ImageError(
                "No orthomosaic image file found (original.tif or display.png)".to_string(),
            )
        })?;

    let (width, height) = match cached_dims {
        Some([w, h]) => (w, h),
        None => {
            image::image_dimensions(&path).map_err(|e| ClipperError::ImageError(e.to_string()))?
        }
    };

    Ok(ResolvedOrthoSource {
        path,
        bounds,
        width,
        height,
    })
}

/// Loads the best source file and raster dimensions from an explicit SQLite connection and binary directory.
fn resolve_ortho_source_with_conn(
    conn: &mut diesel::sqlite::SqliteConnection,
    images_dir: &Path,
    ortho_id: &str,
) -> Result<ResolvedOrthoSource, ClipperError> {
    let target_dir = images_dir.join(ortho_id);
    if !target_dir.is_dir() {
        return Err(ClipperError::OrthoNotFound(ortho_id.to_string()));
    }
    let meta = super::ortho_storage_io::get_ortho_image_with_conn(conn, images_dir, ortho_id)
        .map_err(|_| ClipperError::MissingBounds)?;
    resolve_ortho_source_from_meta(&target_dir, &meta)
}

/// Loads the best source file and raster dimensions from SQLite (`ortho_image`) via [`MapStore`].
fn resolve_ortho_source_image(
    store: &MapStore,
    ortho_id: &str,
) -> Result<ResolvedOrthoSource, ClipperError> {
    let images_dir = get_images_dir();
    store
        .with_connection(|conn| Ok(resolve_ortho_source_with_conn(conn, &images_dir, ortho_id)))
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
    let source = resolve_ortho_source_with_conn(conn, images_dir, ortho_id)?;
    clip_resolved_source_for_aoi(&source, polygon_coords, staging_dir, aoi_id, max_dimension)
}

/// Clips a single PNG sub-image from an orthomosaic matching the AOI polygon bounding box.
///
/// If the clipped size exceeds `max_dimension` (default 2048 px), the sub-image is
/// proportionally downscaled so it can safely be executed by `single_image` plugins
/// without triggering OOM, while still returning accurate WGS84 bounds and GSD.
pub fn clip_orthomosaic_for_aoi_single(
    store: &MapStore,
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let source = resolve_ortho_source_image(store, ortho_id)?;
    clip_resolved_source_for_aoi(&source, polygon_coords, staging_dir, aoi_id, max_dimension)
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

    let img = image::open(&source.path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open source image: {}", e)))?;
    let cropped = img.crop_imm(bbox.min_col, bbox.min_row, bbox.width(), bbox.height());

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
        .map_err(|e| ClipperError::ImageError(format!("Failed to save AOI clip: {}", e)))?;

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
