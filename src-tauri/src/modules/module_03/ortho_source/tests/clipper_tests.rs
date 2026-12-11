//! Unit tests untuk mesin pemotong orthomosaic berbasis AOI (`clipper`).

use crate::modules::module_03::ortho_source::clipper::{
    bounded_dimensions, calculate_slices, compute_clip_gsd_m, crop_raster_region,
    pixel_bbox_to_wgs84_bounds, polygon_to_pixel_bbox, resolve_ortho_source_from_meta,
};
use crate::modules::module_03::ortho_source::clipper_struct::{
    ClipperError, PixelBBox, SliceWindow,
};
use crate::modules::module_03::ortho_source::ortho_metadata_struct::{
    ImageCategory, StoredImageMetadata,
};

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

#[test]
fn test_resolve_ortho_source_from_meta_uses_binary_priority_without_json() {
    let temp = tempfile::tempdir().unwrap();
    let target_dir = temp.path();

    let img = image::RgbImage::new(64, 48);
    img.save(target_dir.join("display.png")).unwrap();

    let meta = StoredImageMetadata {
        schema_version: 1,
        id: "ortho_500".to_string(),
        filename: "ClipTest.tif".to_string(),
        category: ImageCategory::Ortho,
        extension: "png".to_string(),
        file_path: "/map_storage/images/ortho_500/display.png".to_string(),
        size_bytes: 512,
        dimensions: Some([128, 96]),
        thumbnail_url: Some("/map_storage/images/ortho_500/display.png".to_string()),
        bounds: Some([[-7.5, 110.0], [-7.0, 110.5]]),
        aspect_ratio: Some(64.0 / 48.0),
        display_size_bytes: Some(512),
        display_dimensions: Some([64, 48]),
        warnings: None,
        imported_at: Some("2026-12-06T00:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    };

    let resolved = resolve_ortho_source_from_meta(target_dir, &meta).expect("resolve png");
    assert!(resolved.path.ends_with("display.png"));
    assert_eq!((resolved.width, resolved.height), (64, 48));

    let no_bounds_meta = StoredImageMetadata {
        bounds: None,
        ..meta
    };
    assert!(matches!(
        resolve_ortho_source_from_meta(target_dir, &no_bounds_meta),
        Err(ClipperError::MissingBounds)
    ));
}
