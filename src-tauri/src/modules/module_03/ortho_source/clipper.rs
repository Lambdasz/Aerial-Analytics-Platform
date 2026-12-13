//! Georeferenced Raster Clipper & Tiled Slicing Engine (Module 3).
//!
//! Menyediakan kalkulasi pemotongan geospasial murni dari koordinat poligon WGS84
//! ke batas piksel raster orthomosaic, serta pembagian ubin (*tiled slicing*)
//! untuk menjamin penggunaan memori konstan O(1) dan mencegah OOM (*Out Of Memory*).

use std::fs;
use std::path::{Path, PathBuf};

pub use super::clipper_struct::{AoiOrthoClipResult, ClipperError, PixelBBox, SliceWindow};
use super::store::get_images_dir;
use super::types::StoredImageMetadata;
use crate::modules::module_03::db_io::MapStore;

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

/// Pure: Mengonversi koordinat poligon WGS84 `[[lon, lat], ...]` menjadi batas piksel raster.
///
/// **Pre-condition**:
/// - `bounds` berupa `[[south, west], [north, east]]` dengan `south < north` dan `west < east`.
/// - `img_w > 0` dan `img_h > 0`.
/// - `polygon_coords` memiliki minimal 3 koordinat.
///
/// **Post-condition**:
/// - Mengembalikan `PixelBBox` di mana `min_col < max_col` dan `min_row < max_row`
///   dengan batas yang di-clamp ke `[0, img_w]` dan `[0, img_h]`.
/// - Mengembalikan `Err(ClipperError::OutOfBounds)` jika poligon tidak beririsan sama sekali dengan raster.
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

    // Fast-fail: cek irisan spasial (interseksi AABB)
    if poly_max_lon < west || poly_min_lon > east || poly_max_lat < south || poly_min_lat > north {
        return Err(ClipperError::OutOfBounds);
    }

    // Batasi ke dalam jangkauan raster (clamping)
    let clamped_min_lon = poly_min_lon.max(west);
    let clamped_max_lon = poly_max_lon.min(east);
    let clamped_min_lat = poly_min_lat.max(south);
    let clamped_max_lat = poly_max_lat.min(north);

    let span_lon = east - west;
    let span_lat = north - south;

    // Proyeksi koordinat ke piksel
    // Kolom: barat (0) ke timur (img_w)
    // Baris: utara (0) ke selatan (img_h)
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

/// Pure: Mengonversi [`PixelBBox`] kembali menjadi WGS84 `[min_lon, min_lat, max_lon, max_lat]`.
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

/// Pure: Estimasi Ground Sampling Distance (meter/piksel) dari bounds WGS84 dan dimensi potongan.
pub fn compute_clip_gsd_m(bounds: [f64; 4], width: u32, height: u32) -> f64 {
    let pixels = (width as f64) * (height as f64);
    if pixels <= 0.0 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return 0.0;
    }
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    (width_m * height_m / pixels).max(0.0).sqrt()
}

/// Pure: Menentukan dimensi target dengan downscale proporsional bila melebihi `max_dimension`.
pub fn bounded_dimensions(width: u32, height: u32, max_dimension: u32) -> (u32, u32, bool) {
    if max_dimension == 0 || (width <= max_dimension && height <= max_dimension) {
        return (width, height, false);
    }
    let scale = max_dimension as f64 / width.max(height) as f64;
    let new_w = ((width as f64 * scale).round() as u32).max(1);
    let new_h = ((height as f64 * scale).round() as u32).max(1);
    (new_w, new_h, true)
}

/// Pure: Menyaring ID AOI agar aman dipakai dalam nama berkas staging.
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

/// Pure: Membagi bounding box piksel menjadi ubin-ubin slice berukuran tetap.
///
/// **Aturan Slicing**:
/// - Jika lebar $\le 2048$ DAN tinggi $\le 2048$, kembalikan **1 slice tunggal** (tanpa slicing).
/// - Jika dimensi melebihi ambang batas, potong menjadi grid ubin dengan ukuran `chunk_size`
///   (default 1024) dan overlap `overlap` (default 32).
pub fn calculate_slices(bbox: &PixelBBox, chunk_size: u32, overlap: u32) -> Vec<SliceWindow> {
    let w = bbox.width();
    let h = bbox.height();

    // Fast-path: jika area masih dalam toleransi aman single image (<= 2048x2048)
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

/// Memotong wilayah sub-citra dari berkas citra sumber dan menyimpannya sebagai PNG.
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

/// Menghasilkan potongan-potongan slice citra untuk satu Plot dari direktori orthomosaic.
///
/// Memotong orthomosaic berdasarkan poligon plot menjadi satu atau beberapa berkas PNG di `staging_dir`.
///
/// **Strategi Berkas Sumber**:
/// - Metadata koordinat & dimensi dibaca dari tabel SQLite `ortho_image`.
/// - Memprioritaskan `original.tif` jika tersimpan di disk, lalu fallback ke `display.png` atau `display.jpg`.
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

/// Memuat berkas sumber biner dan dimensi raster terbaik menggunakan metadata SQLite `ortho_image`.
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

/// Memuat berkas sumber dan dimensi raster terbaik dari koneksi SQLite & direktori biner eksplisit.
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

/// Memuat berkas sumber dan dimensi raster terbaik dari SQLite (`ortho_image`) via [`MapStore`].
fn resolve_ortho_source_image(
    store: &MapStore,
    ortho_id: &str,
) -> Result<ResolvedOrthoSource, ClipperError> {
    let images_dir = get_images_dir();
    store
        .with_connection(|conn| Ok(resolve_ortho_source_with_conn(conn, &images_dir, ortho_id)))
        .map_err(|e| ClipperError::ImageError(e.to_string()))?
}

/// Memotong satu sub-citra PNG dari orthomosaic menggunakan koneksi SQLite & direktori biner eksplisit.
///
/// Khusus pengujian terisolasi end-to-end (SQLite in-memory + tempdir) tanpa menyentuh state global.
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

/// Memotong satu sub-citra PNG dari orthomosaic sesuai bounding box poligon AOI.
///
/// Jika ukuran potongan melebihi `max_dimension` (default 2048 px), sub-citra
/// diperkecil secara proporsional agar aman dieksekusi oleh plugin `single_image`
/// tanpa memicu OOM, sambil tetap mengembalikan bounds WGS84 dan GSD yang presisi.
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
