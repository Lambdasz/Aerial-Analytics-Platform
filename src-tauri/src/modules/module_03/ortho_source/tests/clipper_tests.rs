//! Unit tests for the AOI-based orthomosaic clipping engine (`clipper`).

use crate::modules::module_03::ortho_source::clipper::clipper_struct::{
    ClipperError, PixelBBox, SliceWindow,
};
use crate::modules::module_03::ortho_source::clipper::{
    bounded_dimensions, calculate_slices, compute_clip_gsd_m, crop_raster_region,
    pixel_bbox_to_wgs84_bounds, polygon_to_pixel_bbox, resolve_ortho_sources_from_meta,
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
    // Plot lies west of the raster (lon 108.0)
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
    // 3000x2500 > 2048x2048 -> split with chunk_size 1024, overlap 32 (step 992)
    let slices = calculate_slices(&bbox, 1024, 32);
    assert!(slices.len() > 1);
    slices.iter().for_each(|slice| {
        assert!(slice.width <= 1024);
        assert!(slice.height <= 1024);
        assert_eq!(slice.total_slices, slices.len());
    });
}

#[test]
fn test_crop_raster_region_pure_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let src_path = temp.path().join("src.png");
    let out_path = temp.path().join("out.png");

    // Create 100x100 test image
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
        project_id: None,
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

    let resolved_list =
        resolve_ortho_sources_from_meta(target_dir, &meta).expect("resolve png candidate");
    assert_eq!(resolved_list.len(), 1);
    let resolved = &resolved_list[0];
    assert!(resolved.path.ends_with("display.png"));
    assert_eq!((resolved.width, resolved.height), (64, 48));

    let no_bounds_meta = StoredImageMetadata {
        bounds: None,
        ..meta
    };
    assert!(matches!(
        resolve_ortho_sources_from_meta(target_dir, &no_bounds_meta),
        Err(ClipperError::MissingBounds)
    ));
}

#[test]
fn test_aoi_clipper_crops_exact_quadrant_pixels_and_builds_valid_plugin_payload() {
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    use diesel::prelude::*;

    use crate::modules::module_03::orm_schema::project;
    use crate::modules::module_03::ortho_source::clipper::clip_orthomosaic_for_aoi_with_conn;
    use crate::modules::module_03::ortho_source::storage::ortho_storage_io::commit_imported_ortho_with_conn;
    use crate::modules::module_03::tests::open_in_memory_orm_db;
    use crate::plugin_manager::models::{ExecutionPayload, ExecutionTarget};

    let mut conn = open_in_memory_orm_db();
    diesel::insert_into(project::table)
        .values((
            project::id.eq("proj_clip_test"),
            project::name.eq("Project Clip Test"),
            project::created_at.eq("2026-12-13T00:00:00Z"),
            project::updated_at.eq("2026-12-13T00:00:00Z"),
        ))
        .execute(&mut conn)
        .expect("seed project");

    let temp = tempfile::tempdir().expect("tempdir");
    let images_dir = temp.path().join("images");
    let staging_dir = temp.path().join("aoi_clips");
    let ortho_id = "ortho_1799000000999";
    let ortho_dir = images_dir.join(ortho_id);
    fs::create_dir_all(&ortho_dir).expect("create ortho dir");

    // 4-quadrant 400x400 orthomosaic:
    // Top-Left = Red, Top-Right = Green, Bottom-Left = Blue, Bottom-Right = Yellow
    let quad_img = image::RgbImage::from_fn(400, 400, |x, y| {
        let rgb = match (x < 200, y < 200) {
            (true, true) => [255, 0, 0],
            (false, true) => [0, 255, 0],
            (true, false) => [0, 0, 255],
            (false, false) => [255, 255, 0],
        };
        image::Rgb(rgb)
    });
    let display_path = ortho_dir.join("display.png");
    quad_img.save(&display_path).expect("save 4-quadrant ortho");

    // Raster bounds: south=-1.24, west=116.80, north=-1.20, east=116.84
    // Top-Right (Green) quadrant spans lon [116.82, 116.84], lat [-1.22, -1.20]
    let ortho_bounds = [[-1.24, 116.80], [-1.20, 116.84]];
    let meta = StoredImageMetadata {
        schema_version: 1,
        id: ortho_id.to_string(),
        project_id: Some("proj_clip_test".to_string()),
        filename: "QuadOrtho.png".to_string(),
        category: ImageCategory::Ortho,
        extension: "png".to_string(),
        file_path: format!("/map_storage/images/{ortho_id}/display.png"),
        size_bytes: fs::metadata(&display_path).expect("meta").len(),
        dimensions: Some([400, 400]),
        thumbnail_url: Some(format!("/map_storage/images/{ortho_id}/display.png")),
        bounds: Some(ortho_bounds),
        aspect_ratio: Some(1.0),
        display_size_bytes: Some(fs::metadata(&display_path).expect("meta").len()),
        display_dimensions: Some([400, 400]),
        warnings: None,
        imported_at: Some("2026-12-13T00:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    };

    commit_imported_ortho_with_conn(&mut conn, &meta, None, "QuadOrtho.png", None)
        .expect("commit project-scoped ortho");

    // AOI polygon strictly inside the Top-Right (Green) quadrant:
    // lon [116.825, 116.835] -> col [250, 350]
    // lat [-1.215, -1.205]   -> row [50, 150]
    // With +10px padding: col [240, 360] (w=120), row [40, 160] (h=120) — still 100% inside Green!
    let aoi_ring = vec![
        [116.825, -1.215],
        [116.835, -1.215],
        [116.835, -1.205],
        [116.825, -1.205],
        [116.825, -1.215],
    ];

    let clip = clip_orthomosaic_for_aoi_with_conn(
        &mut conn,
        &images_dir,
        ortho_id,
        &aoi_ring,
        &staging_dir,
        "aoi_green_quad",
        2048,
    )
    .expect("AOI clip must succeed");

    // 1. Clipped file exists & matches exact cropped dimensions (strictly smaller than 400x400)
    let clipped_path = Path::new(&clip.clipped_image_path);
    assert!(clipped_path.is_file(), "clipped output image must exist");
    assert_eq!((clip.width, clip.height), (120, 120));
    assert!(!clip.was_downscaled);
    assert_eq!(clip.mime_type, "image/png");
    assert!(clip.gsd_m > 0.0);

    // 2. Pixel data inside the clipped file is pure Green (0, 255, 0) — proves exact AOI crop
    let decoded = image::open(clipped_path)
        .expect("decode clipped PNG")
        .to_rgb8();
    assert_eq!(decoded.dimensions(), (120, 120));
    [(0, 0), (60, 60), (119, 119), (10, 110), (110, 10)]
        .into_iter()
        .for_each(|(sx, sy)| {
            assert_eq!(
                decoded.get_pixel(sx, sy).0,
                [0, 255, 0],
                "pixel ({sx}, {sy}) in clipped AOI image must match Green Top-Right quadrant"
            );
        });

    // 3. Clipped geographic bounds strictly cover the AOI inside Top-Right quadrant
    assert!(clip.bounds[0] >= 116.82 && clip.bounds[0] <= 116.825);
    assert!(clip.bounds[2] >= 116.835 && clip.bounds[2] <= 116.84);
    assert!(clip.bounds[1] >= -1.22 && clip.bounds[1] <= -1.215);
    assert!(clip.bounds[3] >= -1.205 && clip.bounds[3] <= -1.20);

    // 4. Plugin input payload (payload.yaml) receives the exact clipped file, bounds & AOI
    let mut parameters = HashMap::new();
    parameters.insert("image_bounds".to_string(), serde_json::json!(clip.bounds));
    let payload = ExecutionPayload {
        execution_id: "exec_clip_verify_01".to_string(),
        session_id: None,
        output_dir: temp.path().join("plugin_out").to_string_lossy().to_string(),
        target: ExecutionTarget {
            granularity: "single_image".to_string(),
            image_path: clip.clipped_image_path.clone(),
            mime_type: clip.mime_type.clone(),
            metadata: Some(serde_json::json!({
                "resolution": [clip.width, clip.height],
                "gps": { "lat": clip.center_lat, "lon": clip.center_lon },
                "gsd_m": clip.gsd_m,
                "georeference": { "crs": "EPSG:4326", "bounds": clip.bounds }
            })),
        },
        aoi: Some(serde_json::json!({
            "type": "geojson_polygon",
            "geometry": { "type": "Polygon", "coordinates": [aoi_ring] }
        })),
        parameters,
    };

    let yaml = serde_yaml::to_string(&payload).expect("serialize plugin payload.yaml");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).expect("parse payload.yaml");
    assert_eq!(
        parsed["target"]["image_path"].as_str(),
        Some(clip.clipped_image_path.as_str())
    );
    assert_eq!(parsed["target"]["mime_type"].as_str(), Some("image/png"));
    assert!(
        parsed["parameters"]["image_bounds"].is_sequence(),
        "image_bounds must be delivered in plugin parameters"
    );
    assert!(
        parsed["aoi"]["geometry"]["coordinates"].is_sequence(),
        "AOI polygon must be delivered in plugin payload"
    );
}

#[test]
fn test_crop_raster_region_decodes_stripped_tiff_natively() {
    use std::fs::File;
    use std::io::BufWriter;
    use tiff::encoder::colortype::RGB8;
    use tiff::encoder::TiffEncoder;

    let temp = tempfile::tempdir().expect("tempdir");
    let tif_path = temp.path().join("original.tif");
    let out_path = temp.path().join("crop.png");

    // 4-quadrant 64x64 RGB8 TIFF: Top-Left=Red, Top-Right=Green, Bottom-Left=Blue, Bottom-Right=Yellow
    let pixels: Vec<u8> = (0..64u32)
        .flat_map(|y| {
            (0..64u32).flat_map(move |x| match (x < 32, y < 32) {
                (true, true) => [255u8, 0, 0],
                (false, true) => [0u8, 255, 0],
                (true, false) => [0u8, 0, 255],
                (false, false) => [255u8, 255, 0],
            })
        })
        .collect();

    {
        let file = File::create(&tif_path).expect("create tiff");
        let mut encoder = TiffEncoder::new(BufWriter::new(file)).expect("tiff encoder");
        encoder
            .write_image::<RGB8>(64, 64, &pixels)
            .expect("write RGB8 TIFF");
    }

    // Crop strictly inside Top-Right (Green) quadrant: x in [36..56], y in [4..24]
    let window = SliceWindow {
        slice_index: 0,
        total_slices: 1,
        col_offset: 36,
        row_offset: 4,
        width: 20,
        height: 20,
    };

    crop_raster_region(&tif_path, &window, &out_path).expect("native TIFF crop must succeed");
    let decoded = image::open(&out_path).expect("decode output png").to_rgb8();
    assert_eq!(decoded.dimensions(), (20, 20));
    [(0, 0), (10, 10), (19, 19)].into_iter().for_each(|(x, y)| {
        assert_eq!(decoded.get_pixel(x, y).0, [0, 255, 0]);
    });
}

#[test]
fn test_clip_aoi_and_plot_fall_back_to_display_png_when_original_tif_is_unreadable() {
    use std::fs;
    use std::path::Path;

    use diesel::prelude::*;

    use crate::modules::module_03::orm_schema::project;
    use crate::modules::module_03::ortho_source::clipper::{
        clip_orthomosaic_for_aoi_with_conn, clip_orthomosaic_for_plot_with_conn,
    };
    use crate::modules::module_03::ortho_source::storage::ortho_storage_io::commit_imported_ortho_with_conn;
    use crate::modules::module_03::tests::open_in_memory_orm_db;

    let mut conn = open_in_memory_orm_db();
    diesel::insert_into(project::table)
        .values((
            project::id.eq("proj_fallback_test"),
            project::name.eq("Project Fallback Test"),
            project::created_at.eq("2026-12-14T00:00:00Z"),
            project::updated_at.eq("2026-12-14T00:00:00Z"),
        ))
        .execute(&mut conn)
        .expect("seed project");

    let temp = tempfile::tempdir().expect("tempdir");
    let images_dir = temp.path().join("images");
    let aoi_staging = temp.path().join("aoi_staging");
    let plot_staging = temp.path().join("plot_staging");
    let ortho_id = "ortho_1799000001001";
    let ortho_dir = images_dir.join(ortho_id);
    fs::create_dir_all(&ortho_dir).expect("create ortho dir");

    // Place an unreadable/unsupported `original.tif` claiming 4000x4000 dimensions
    fs::write(ortho_dir.join("original.tif"), b"NOT_A_DECODABLE_TIFF").expect("write bad tif");

    // Place a valid 400x400 4-quadrant `display.png` (Top-Right = Green)
    let quad_img = image::RgbImage::from_fn(400, 400, |x, y| {
        let rgb = match (x < 200, y < 200) {
            (true, true) => [255, 0, 0],
            (false, true) => [0, 255, 0],
            (true, false) => [0, 0, 255],
            (false, false) => [255, 255, 0],
        };
        image::Rgb(rgb)
    });
    let display_path = ortho_dir.join("display.png");
    quad_img.save(&display_path).expect("save display.png");

    let ortho_bounds = [[-1.24, 116.80], [-1.20, 116.84]];
    let meta = StoredImageMetadata {
        schema_version: 1,
        id: ortho_id.to_string(),
        project_id: Some("proj_fallback_test".to_string()),
        filename: "YCbCrFallback.tif".to_string(),
        category: ImageCategory::Ortho,
        extension: "tif".to_string(),
        file_path: format!("/map_storage/images/{ortho_id}/display.png"),
        size_bytes: fs::metadata(&display_path).expect("meta").len(),
        dimensions: Some([4000, 4000]),
        thumbnail_url: Some(format!("/map_storage/images/{ortho_id}/display.png")),
        bounds: Some(ortho_bounds),
        aspect_ratio: Some(1.0),
        display_size_bytes: Some(fs::metadata(&display_path).expect("meta").len()),
        display_dimensions: Some([400, 400]),
        warnings: None,
        imported_at: Some("2026-12-14T00:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    };
    commit_imported_ortho_with_conn(&mut conn, &meta, None, "YCbCrFallback.tif", None)
        .expect("commit ortho");

    // AOI strictly inside the Top-Right (Green) quadrant
    let aoi_ring = vec![
        [116.825, -1.215],
        [116.835, -1.215],
        [116.835, -1.205],
        [116.825, -1.205],
        [116.825, -1.215],
    ];

    // 1. AOI clipper falls back to display.png using display_dimensions (400x400 -> 120x120 clip)
    let aoi_clip = clip_orthomosaic_for_aoi_with_conn(
        &mut conn,
        &images_dir,
        ortho_id,
        &aoi_ring,
        &aoi_staging,
        "aoi_fb",
        2048,
    )
    .expect("AOI clip must fall back to display.png");
    assert_eq!((aoi_clip.width, aoi_clip.height), (120, 120));
    let aoi_decoded = image::open(Path::new(&aoi_clip.clipped_image_path))
        .expect("decode aoi fallback png")
        .to_rgb8();
    assert_eq!(aoi_decoded.get_pixel(60, 60).0, [0, 255, 0]);

    // 2. Plot clipper (Module 9 path) also falls back to display.png accurately
    let plot_slices = clip_orthomosaic_for_plot_with_conn(
        &mut conn,
        &images_dir,
        ortho_id,
        &aoi_ring,
        &plot_staging,
        "plot_fb",
    )
    .expect("Plot clip must fall back to display.png");
    assert_eq!(plot_slices.len(), 1);
    let plot_decoded = image::open(&plot_slices[0])
        .expect("decode plot fallback png")
        .to_rgb8();
    assert_eq!(plot_decoded.dimensions(), (120, 120));
    assert_eq!(plot_decoded.get_pixel(60, 60).0, [0, 255, 0]);
}
