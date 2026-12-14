//! Georeferenced Raster Clipper & Tiled Slicing Engine (Module 3).
//!
//! Coordinates source fallback resolution (`original.tif` -> `display.png` -> `display.jpg`)
//! for AOI single-image clips and Plot multi-slice clips.

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::super::store::get_images_dir;
use super::super::types::StoredImageMetadata;
use super::clipper_geometry_logic::{
    bounded_dimensions, calculate_slices, compute_clip_gsd_m, pixel_bbox_to_wgs84_bounds,
    polygon_to_pixel_bbox, sanitize_clip_token,
};
use super::clipper_struct::{AoiOrthoClipResult, ClipperError, ResolvedOrthoSource, SliceWindow};
use super::clipper_tiff_io::{crop_raster_region, decode_cropped_region, read_source_dimensions};
use crate::modules::module_03::db_io::MapStore;

/// Tries clipping each source candidate in priority order, falling back only on `ImageError`.
fn try_sources_with_fallback<T, F>(
    sources: &[ResolvedOrthoSource],
    label: &str,
    mut attempt_fn: F,
) -> Result<T, ClipperError>
where
    F: FnMut(&ResolvedOrthoSource) -> Result<T, ClipperError>,
{
    let outcome = sources
        .iter()
        .try_fold(None::<ClipperError>, |_last_err, source| {
            match attempt_fn(source) {
                Ok(value) => ControlFlow::Break(Ok(value)),
                Err(err @ ClipperError::ImageError(_)) => {
                    eprintln!(
                        "[WARN] {label} clipper failed on '{}' ({err}); trying next fallback candidate.",
                        source.path.display()
                    );
                    ControlFlow::Continue(Some(err))
                }
                Err(err) => ControlFlow::Break(Err(err)),
            }
        });

    match outcome {
        ControlFlow::Break(result) => result,
        ControlFlow::Continue(Some(last_err)) => Err(last_err),
        ControlFlow::Continue(None) => Err(ClipperError::ImageError(
            "No readable orthomosaic image candidate found".to_string(),
        )),
    }
}

/// Generates cropped image slices for a single Plot from the orthomosaic directory.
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

fn clip_resolved_source_for_plot(
    source: &ResolvedOrthoSource,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    let bbox = polygon_to_pixel_bbox(
        polygon_coords,
        source.bounds,
        source.width,
        source.height,
        10,
    )?;
    let slices = calculate_slices(&bbox, 1024, 32);

    slices
        .iter()
        .map(|slice| {
            let filename = format!(
                "clip_{}_slice_{}_of_{}.png",
                plot_id,
                slice.slice_index + 1,
                slice.total_slices
            );
            let out_path = staging_dir.join(filename);
            crop_raster_region(&source.path, slice, &out_path)?;
            Ok(out_path)
        })
        .collect()
}

fn clip_sources_for_plot(
    sources: &[ResolvedOrthoSource],
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    fs::create_dir_all(staging_dir)?;
    try_sources_with_fallback(sources, "Plot", |source| {
        clip_resolved_source_for_plot(source, polygon_coords, staging_dir, plot_id)
    })
}

/// Resolves one existing candidate raster file and its pixel dimensions.
fn resolve_candidate_source(
    path: PathBuf,
    cached_dims: Option<[u32; 2]>,
    bounds: [[f64; 2]; 2],
) -> Option<ResolvedOrthoSource> {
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
}

/// Resolves all existing binary source candidates in priority order (`original.tif`,
/// `display.png`, `display.jpg`), pairing each file with its own pixel dimensions.
pub(in crate::modules::module_03::ortho_source) fn resolve_ortho_sources_from_meta(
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
        .filter_map(|(path, dims)| resolve_candidate_source(path, dims, bounds))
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
    let meta = super::super::storage::ortho_storage_io::get_ortho_image_with_conn(
        conn, images_dir, ortho_id,
    )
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

/// Clips a single PNG sub-image from an orthomosaic using an explicit SQLite connection.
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
    try_sources_with_fallback(sources, "AOI", |source| {
        clip_resolved_source_for_aoi(source, polygon_coords, staging_dir, aoi_id, max_dimension)
    })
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
