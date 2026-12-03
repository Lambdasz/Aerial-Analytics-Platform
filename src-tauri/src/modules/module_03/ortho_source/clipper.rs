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
            "Poligon membutuhkan minimal 3 koordinat posisi".to_string(),
        ));
    }
    if img_w == 0 || img_h == 0 {
        return Err(ClipperError::InvalidGeometry(
            "Dimensi citra tidak valid (0 piksel)".to_string(),
        ));
    }

    let south = bounds[0][0];
    let west = bounds[0][1];
    let north = bounds[1][0];
    let east = bounds[1][1];

    if south >= north || west >= east {
        return Err(ClipperError::InvalidGeometry(
            "Batas koordinat raster tidak valid (south >= north atau west >= east)".to_string(),
        ));
    }

    let mut poly_min_lon = f64::INFINITY;
    let mut poly_max_lon = f64::NEG_INFINITY;
    let mut poly_min_lat = f64::INFINITY;
    let mut poly_max_lat = f64::NEG_INFINITY;

    for point in polygon_coords {
        let lon = point[0];
        let lat = point[1];
        if lon < poly_min_lon {
            poly_min_lon = lon;
        }
        if lon > poly_max_lon {
            poly_max_lon = lon;
        }
        if lat < poly_min_lat {
            poly_min_lat = lat;
        }
        if lat > poly_max_lat {
            poly_max_lat = lat;
        }
    }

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
    const METERS_PER_DEGREE_LAT: f64 = 111_320.0;
    let pixels = (width as f64) * (height as f64);
    if pixels <= 0.0 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return 0.0;
    }
    let center_lat = (bounds[1] + bounds[3]) / 2.0;
    let width_m = (bounds[2] - bounds[0]) * METERS_PER_DEGREE_LAT * center_lat.to_radians().cos();
    let height_m = (bounds[3] - bounds[1]) * METERS_PER_DEGREE_LAT;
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

    let mut windows = Vec::new();
    let mut row = bbox.min_row;

    while row < bbox.max_row {
        let slice_h = chunk.min(bbox.max_row - row);
        let mut col = bbox.min_col;

        while col < bbox.max_col {
            let slice_w = chunk.min(bbox.max_col - col);

            windows.push(SliceWindow {
                slice_index: 0, // diisi nanti
                total_slices: 0,
                col_offset: col,
                row_offset: row,
                width: slice_w,
                height: slice_h,
            });

            if col + slice_w >= bbox.max_col {
                break;
            }
            col += step;
        }

        if row + slice_h >= bbox.max_row {
            break;
        }
        row += step;
    }

    let total = windows.len();
    for (i, win) in windows.iter_mut().enumerate() {
        win.slice_index = i;
        win.total_slices = total;
    }

    windows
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
        .map_err(|e| ClipperError::ImageError(format!("Gagal membuka citra sumber: {}", e)))?;

    let cropped = img.crop_imm(
        window.col_offset,
        window.row_offset,
        window.width,
        window.height,
    );

    cropped
        .save(output_path)
        .map_err(|e| ClipperError::ImageError(format!("Gagal menyimpan potongan citra: {}", e)))?;

    Ok(())
}

/// Menghasilkan potongan-potongan slice citra untuk satu Plot dari direktori orthomosaic.
///
/// **Strategi Berkas Sumber**:
/// - Memprioritaskan `original.tif` jika tersimpan di disk.
/// - Fallback otomatis ke `display.png` atau `display.jpg` jika berkas asli tidak ada.
pub fn clip_orthomosaic_for_plot(
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    plot_id: &str,
) -> Result<Vec<PathBuf>, ClipperError> {
    let target_dir = get_images_dir().join(ortho_id);
    if !target_dir.is_dir() {
        return Err(ClipperError::OrthoNotFound(ortho_id.to_string()));
    }

    let meta_file = target_dir.join("meta.json");
    if !meta_file.is_file() {
        return Err(ClipperError::MissingBounds);
    }

    let meta_content = fs::read_to_string(&meta_file)?;
    let meta: StoredImageMetadata =
        serde_json::from_str(&meta_content).map_err(|_| ClipperError::MissingBounds)?;

    let bounds = meta.bounds.ok_or(ClipperError::MissingBounds)?;

    // Tentukan berkas sumber citra: original.tif > display.png > display.jpg
    let original_tif = target_dir.join("original.tif");
    let display_png = target_dir.join("display.png");
    let display_jpg = target_dir.join("display.jpg");

    let (src_path, img_w, img_h) = if original_tif.is_file() {
        let (w, h) = if let Some([w, h]) = meta.dimensions {
            (w, h)
        } else {
            image::image_dimensions(&original_tif)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (original_tif, w, h)
    } else if display_png.is_file() {
        let (w, h) = if let Some([w, h]) = meta.display_dimensions {
            (w, h)
        } else {
            image::image_dimensions(&display_png)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (display_png, w, h)
    } else if display_jpg.is_file() {
        let (w, h) = if let Some([w, h]) = meta.display_dimensions {
            (w, h)
        } else {
            image::image_dimensions(&display_jpg)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (display_jpg, w, h)
    } else {
        return Err(ClipperError::ImageError(
            "Tidak ditemukan berkas citra orthomosaic (original.tif atau display.png)".to_string(),
        ));
    };

    let bbox = polygon_to_pixel_bbox(polygon_coords, bounds, img_w, img_h, 10)?;
    let slices = calculate_slices(&bbox, 1024, 32);

    fs::create_dir_all(staging_dir)?;

    let mut generated_paths = Vec::with_capacity(slices.len());
    for slice in &slices {
        let slice_filename = format!(
            "clip_{}_slice_{}_of_{}.png",
            plot_id,
            slice.slice_index + 1,
            slice.total_slices
        );
        let out_path = staging_dir.join(slice_filename);
        crop_raster_region(&src_path, slice, &out_path)?;
        generated_paths.push(out_path);
    }

    Ok(generated_paths)
}

struct ResolvedOrthoSource {
    path: PathBuf,
    bounds: [[f64; 2]; 2],
    width: u32,
    height: u32,
}

/// Memuat berkas sumber dan dimensi raster terbaik dari direktori orthomosaic.
fn resolve_ortho_source_image(ortho_id: &str) -> Result<ResolvedOrthoSource, ClipperError> {
    let target_dir = get_images_dir().join(ortho_id);
    if !target_dir.is_dir() {
        return Err(ClipperError::OrthoNotFound(ortho_id.to_string()));
    }

    let meta_file = target_dir.join("meta.json");
    if !meta_file.is_file() {
        return Err(ClipperError::MissingBounds);
    }

    let meta_content = fs::read_to_string(&meta_file)?;
    let meta: StoredImageMetadata =
        serde_json::from_str(&meta_content).map_err(|_| ClipperError::MissingBounds)?;

    let bounds = meta.bounds.ok_or(ClipperError::MissingBounds)?;

    let original_tif = target_dir.join("original.tif");
    let display_png = target_dir.join("display.png");
    let display_jpg = target_dir.join("display.jpg");

    let (path, width, height) = if original_tif.is_file() {
        let (w, h) = if let Some([w, h]) = meta.dimensions {
            (w, h)
        } else {
            image::image_dimensions(&original_tif)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (original_tif, w, h)
    } else if display_png.is_file() {
        let (w, h) = if let Some([w, h]) = meta.display_dimensions {
            (w, h)
        } else {
            image::image_dimensions(&display_png)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (display_png, w, h)
    } else if display_jpg.is_file() {
        let (w, h) = if let Some([w, h]) = meta.display_dimensions {
            (w, h)
        } else {
            image::image_dimensions(&display_jpg)
                .map_err(|e| ClipperError::ImageError(e.to_string()))?
        };
        (display_jpg, w, h)
    } else {
        return Err(ClipperError::ImageError(
            "Tidak ditemukan berkas citra orthomosaic (original.tif atau display.png)".to_string(),
        ));
    };

    Ok(ResolvedOrthoSource {
        path,
        bounds,
        width,
        height,
    })
}

/// Memotong satu sub-citra PNG dari orthomosaic sesuai bounding box poligon AOI.
///
/// Jika ukuran potongan melebihi `max_dimension` (default 2048 px), sub-citra
/// diperkecil secara proporsional agar aman dieksekusi oleh plugin `single_image`
/// tanpa memicu OOM, sambil tetap mengembalikan bounds WGS84 dan GSD yang presisi.
pub fn clip_orthomosaic_for_aoi_single(
    ortho_id: &str,
    polygon_coords: &[[f64; 2]],
    staging_dir: &Path,
    aoi_id: &str,
    max_dimension: u32,
) -> Result<AoiOrthoClipResult, ClipperError> {
    let source = resolve_ortho_source_image(ortho_id)?;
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
        .map_err(|e| ClipperError::ImageError(format!("Gagal membuka citra sumber: {}", e)))?;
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
        .map_err(|e| ClipperError::ImageError(format!("Gagal menyimpan potongan AOI: {}", e)))?;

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

// ============================================================================
// 3. UNIT TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_polygon_to_pixel_bbox_inside() {
        // Raster: south = -7.5, west = 110.0, north = -7.0, east = 110.5, 1000x1000 px
        let bounds = [[-7.5, 110.0], [-7.0, 110.5]];
        let poly = vec![
            [110.1, -7.4],
            [110.3, -7.4],
            [110.3, -7.2],
            [110.1, -7.2],
            [110.1, -7.4],
        ];

        let bbox = polygon_to_pixel_bbox(&poly, bounds, 1000, 1000, 0).unwrap();
        // lon: 110.1 -> (110.1 - 110.0)/0.5 * 1000 = 200
        // lon: 110.3 -> (110.3 - 110.0)/0.5 * 1000 = 600
        // lat: -7.2 -> (-7.0 - (-7.2))/0.5 * 1000 = 400
        // lat: -7.4 -> (-7.0 - (-7.4))/0.5 * 1000 = 800
        assert_eq!(bbox.min_col, 200);
        assert_eq!(bbox.max_col, 600);
        assert_eq!(bbox.min_row, 400);
        assert_eq!(bbox.max_row, 800);
        assert_eq!(bbox.width(), 400);
        assert_eq!(bbox.height(), 400);
    }

    #[test]
    fn test_polygon_to_pixel_bbox_outside_returns_error() {
        let bounds = [[-7.5, 110.0], [-7.0, 110.5]];
        // Plot berada di barat raster (lon 108.0)
        let poly = vec![
            [108.1, -7.4],
            [108.3, -7.4],
            [108.3, -7.2],
            [108.1, -7.2],
            [108.1, -7.4],
        ];

        let res = polygon_to_pixel_bbox(&poly, bounds, 1000, 1000, 0);
        assert!(matches!(res, Err(ClipperError::OutOfBounds)));
    }

    #[test]
    fn test_calculate_slices_below_threshold_single_window() {
        let bbox = PixelBBox {
            min_col: 100,
            min_row: 100,
            max_col: 1600,
            max_row: 1500,
        };
        // 1500x1400 <= 2048x2048 -> single slice
        let slices = calculate_slices(&bbox, 1024, 32);
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].slice_index, 0);
        assert_eq!(slices[0].total_slices, 1);
        assert_eq!(slices[0].width, 1500);
        assert_eq!(slices[0].height, 1400);
    }

    #[test]
    fn test_calculate_slices_above_threshold_grid() {
        let bbox = PixelBBox {
            min_col: 0,
            min_row: 0,
            max_col: 3000,
            max_row: 2500,
        };
        // 3000x2500 > 2048x2048 -> dipecah dengan chunk_size 1024, overlap 32 (step 992)
        let slices = calculate_slices(&bbox, 1024, 32);
        assert!(slices.len() > 1);
        for slice in &slices {
            assert!(slice.width <= 1024);
            assert!(slice.height <= 1024);
            assert_eq!(slice.total_slices, slices.len());
        }
    }

    #[test]
    fn test_crop_raster_region_pure_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let src_path = temp.path().join("src.png");
        let out_path = temp.path().join("out.png");

        // Buat citra uji 100x100
        let img = image::RgbImage::new(100, 100);
        img.save(&src_path).unwrap();

        let window = SliceWindow {
            slice_index: 0,
            total_slices: 1,
            col_offset: 10,
            row_offset: 20,
            width: 30,
            height: 40,
        };

        crop_raster_region(&src_path, &window, &out_path).unwrap();
        assert!(out_path.exists());

        let cropped_meta = image::image_dimensions(&out_path).unwrap();
        assert_eq!(cropped_meta, (30, 40));
    }

    #[test]
    fn test_pixel_bbox_to_wgs84_bounds_roundtrip() {
        let ortho_bounds = [[-7.5, 110.0], [-7.0, 110.5]];
        let bbox = PixelBBox {
            min_col: 200,
            min_row: 400,
            max_col: 600,
            max_row: 800,
        };
        let bounds = pixel_bbox_to_wgs84_bounds(&bbox, ortho_bounds, 1000, 1000);
        assert!((bounds[0] - 110.1).abs() < 1e-9);
        assert!((bounds[1] - (-7.4)).abs() < 1e-9);
        assert!((bounds[2] - 110.3).abs() < 1e-9);
        assert!((bounds[3] - (-7.2)).abs() < 1e-9);

        let gsd = compute_clip_gsd_m(bounds, 400, 400);
        assert!(gsd > 0.0);
    }

    #[test]
    fn test_bounded_dimensions_preserves_aspect_ratio() {
        assert_eq!(bounded_dimensions(1200, 800, 2048), (1200, 800, false));
        let (w, h, scaled) = bounded_dimensions(4096, 2048, 2048);
        assert!(scaled);
        assert_eq!(w, 2048);
        assert_eq!(h, 1024);
    }
}
