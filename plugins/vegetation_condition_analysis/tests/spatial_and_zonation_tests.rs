use serde_json::json;

use vegetation_condition::domain::{
    bounds_from_aoi, bounds_from_geometry, bounds_from_gps_metadata, cell_dominant, compare_plots,
    evaluate_plot, generate_zonation, generate_zonation_with_aoi, point_in_polygon,
    polygon_pixel_mask, rank_plots_descending, resolve_bounds, resolve_gsd,
};
use vegetation_condition::models::{
    BinaryMask, CanopyContext, GeoBounds, GeoPoint, PlotQuery, PlotResult, RasterExtent,
    ASSUMED_HFOV_DEG,
};
use vegetation_condition::views::{clip_ring_to_rect, zonation_geojson_with_aoi};

#[test]
fn gsd_and_bounds_use_module4_calculators_and_priority_fallbacks() {
    let meta_hfov = json!({ "relative_altitude": 100.0 });
    let gsd_hfov = resolve_gsd(&meta_hfov, (4000, 3000)).expect("hfov gsd");
    let expected_hfov = rgb_vegetation::calculate_gsd_from_hfov(100.0, ASSUMED_HFOV_DEG, 4000);
    assert!((gsd_hfov - expected_hfov).abs() < 1e-12);

    let meta_focal = json!({ "relative_altitude": 100.0, "focal_length_35mm": 24.0 });
    let gsd_focal = resolve_gsd(&meta_focal, (4000, 3000)).expect("focal gsd");
    let expected_focal = rgb_vegetation::calculate_gsd(100.0, 24.0, 4000, 3000);
    assert!((gsd_focal - expected_focal).abs() < 1e-12);

    let meta_app = json!({ "relative_altitude": 100.0, "focal_length_35mm": 24.0, "gsd_m": 0.02 });
    assert_eq!(resolve_gsd(&meta_app, (4000, 3000)), Some(0.02));
    let app_only = json!({ "gps": { "lat": 0.0, "lon": 100.0 }, "gsd_m": 0.02 });
    assert!(bounds_from_gps_metadata(&app_only, (400, 300)).is_some());

    let gps_meta = json!({ "gps": { "lat": 0.0, "lon": 100.0 }, "relative_altitude": 100.0 });
    let gps_bounds = bounds_from_gps_metadata(&gps_meta, (400, 300)).expect("gps bounds");
    assert!(gps_bounds.as_array()[2] > gps_bounds.as_array()[0]);

    let geom = json!({
        "type": "Polygon",
        "coordinates": [[[1.0, 2.0], [3.0, 0.5], [2.0, 4.0]]]
    });
    assert_eq!(
        bounds_from_geometry(&geom).expect("geom bounds"),
        GeoBounds([1.0, 0.5, 3.0, 4.0])
    );

    let aoi_payload = json!({
        "aoi": { "geometry": { "coordinates": [5.0, 6.0, 7.0, 8.0] } }
    });
    assert_eq!(
        bounds_from_aoi(&aoi_payload),
        Some(GeoBounds([5.0, 6.0, 7.0, 8.0]))
    );

    let override_payload = json!({
        "parameters": { "image_bounds": [10.0, 20.0, 11.0, 21.0] },
        "aoi": { "geometry": { "coordinates": [5.0, 6.0, 7.0, 8.0] } },
        "target": { "metadata": {} }
    });
    assert_eq!(
        resolve_bounds(&override_payload, (100, 100)),
        Some(GeoBounds([10.0, 20.0, 11.0, 21.0]))
    );
}

#[test]
fn ray_casting_point_in_polygon_and_pixel_selector_mask() {
    let ring = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
    assert!(point_in_polygon(GeoPoint { lon: 1.0, lat: 1.0 }, &ring));
    assert!(!point_in_polygon(GeoPoint { lon: 3.0, lat: 1.0 }, &ring));
    assert!(!point_in_polygon(
        GeoPoint { lon: 1.0, lat: 1.0 },
        &[(0.0, 0.0)]
    ));

    let extent = RasterExtent {
        bounds: GeoBounds([0.0, 0.0, 4.0, 4.0]),
        width: 4,
        height: 4,
    };
    let mask = polygon_pixel_mask(&extent, &ring);
    assert_eq!(mask.iter().filter(|&&k| k).count(), 4);
}

#[test]
fn zonation_covers_every_pixel_once_and_validates_grid_bounds() {
    let canopy = BinaryMask {
        width: 7,
        height: 5,
        data: vec![1; 35],
    };
    let vari = vec![0.4; 35];
    let classes = vec![3; 35];
    let ctx = CanopyContext {
        canopy: &canopy,
        vari_grid: &vari,
        classes: &classes,
    };

    let cells = generate_zonation(&ctx, 3).expect("3x3 zonation");
    assert_eq!(cells.len(), 9);
    assert_eq!(cells.iter().map(|c| c.total_pixels).sum::<usize>(), 35);
    assert_eq!(cells.iter().map(|c| c.canopy_pixels).sum::<usize>(), 35);
    assert!(cells.iter().all(|c| cell_dominant(c).0 == "vigorous"));

    assert!(generate_zonation(&ctx, 0).is_err());
    assert!(generate_zonation(&ctx, 65).is_err());
}

#[test]
fn plot_evaluation_and_ranking_order_descending_by_vari() {
    let canopy = BinaryMask {
        width: 4,
        height: 1,
        data: vec![1, 1, 0, 1],
    };
    let vari = [0.4, 0.1, 0.0, 0.3];
    let classes = [3, 2, 0, 3];
    let ctx = CanopyContext {
        canopy: &canopy,
        vari_grid: &vari,
        classes: &classes,
    };

    let res = evaluate_plot(
        &ctx,
        &PlotQuery {
            plot_id: "Plot_A",
            keep: &[true, true, true, false],
        },
    );
    assert_eq!(res.total_pixels, 3);
    assert_eq!(res.canopy_pixels, 2);
    assert!((res.mean_vari - 0.25).abs() < 1e-9);
    assert_eq!(res.dominant_condition, "vigorous");

    let mk = |id: &str, v: f64| PlotResult {
        plot_id: id.into(),
        canopy_pixels: 10,
        total_pixels: 10,
        mean_vari: v,
        vigorous_pct: 50.0,
        moderate_pct: 50.0,
        severe_pct: 0.0,
        dominant_condition: "vigorous".into(),
    };
    let plots = [mk("low", -0.1), mk("high", 0.4), mk("mid", 0.2)];
    let ranked = rank_plots_descending(&plots);
    assert_eq!(
        ranked
            .iter()
            .map(|p| p.plot_id.as_str())
            .collect::<Vec<_>>(),
        vec!["high", "mid", "low"]
    );
    assert_eq!(
        compare_plots(&plots),
        (Some("high".into()), Some("low".into()))
    );
    assert_eq!(compare_plots(&[]), (None, None));
}

#[test]
fn app_footprint_comes_after_the_aoi_and_before_gps() {
    let metadata = json!({
        "gps": { "lat": 0.0, "lon": 100.0 },
        "gsd_m": 0.02,
        "bounds": [99.9, -0.1, 100.1, 0.1]
    });
    let payload = json!({ "parameters": {}, "target": { "metadata": metadata } });
    assert_eq!(
        resolve_bounds(&payload, (4000, 3000)),
        Some(GeoBounds([99.9, -0.1, 100.1, 0.1]))
    );
    let with_aoi = json!({
        "parameters": {},
        "aoi": { "geometry": { "type": "Polygon",
            "coordinates": [[[1.0, 2.0], [3.0, 0.5], [2.0, 4.0]]] } },
        "target": { "metadata": metadata }
    });
    assert_eq!(
        resolve_bounds(&with_aoi, (4000, 3000)),
        Some(GeoBounds([1.0, 0.5, 3.0, 4.0]))
    );
}

#[test]
fn triangular_aoi_omits_outside_cells_and_clips_boundary_polygons() {
    let extent = RasterExtent {
        bounds: GeoBounds([0.0, 0.0, 4.0, 4.0]),
        width: 4,
        height: 4,
    };
    let triangle = [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0), (0.0, 0.0)];
    let keep = polygon_pixel_mask(&extent, &triangle);
    let expected_aoi_pixels = keep.iter().filter(|&&inside| inside).count();
    let canopy_data: Vec<u8> = keep.iter().map(|&inside| u8::from(inside)).collect();
    let canopy = BinaryMask {
        width: 4,
        height: 4,
        data: canopy_data,
    };
    let vari = vec![0.4; 16];
    let classes: Vec<u8> = keep
        .iter()
        .map(|&inside| if inside { 3 } else { 0 })
        .collect();
    let ctx = CanopyContext {
        canopy: &canopy,
        vari_grid: &vari,
        classes: &classes,
    };

    let cells = generate_zonation_with_aoi(&ctx, (2, Some(&keep))).expect("triangle zonation");
    // Top-right cell (row=0, col=1) lies completely outside the triangle (lon + lat > 4).
    assert_eq!(cells.len(), 3);
    assert_eq!(
        cells.iter().map(|c| c.total_pixels).sum::<usize>(),
        expected_aoi_pixels
    );
    assert!(cells.iter().all(|c| c.canopy_pixels == c.total_pixels));

    let geojson = zonation_geojson_with_aoi(&cells, (&extent, Some(&triangle)));
    let features = geojson["features"].as_array().expect("features array");
    assert_eq!(features.len(), 3);
    assert!(features.iter().all(|feature| {
        let props = &feature["properties"];
        let ring = feature["geometry"]["coordinates"][0]
            .as_array()
            .expect("clipped ring");
        let closed = ring.len() >= 4 && ring.first() == ring.last();
        let inside_triangle = ring.iter().all(|pt| {
            let lon = pt[0].as_f64().expect("lon");
            let lat = pt[1].as_f64().expect("lat");
            lon >= -1e-9 && lat >= -1e-9 && lon + lat <= 4.0 + 1e-9
        });
        closed
            && inside_triangle
            && props["canopy_pct"].as_f64() == Some(100.0)
            && props["dominant_condition"] == "vigorous"
            && props["condition_class"] == "vigorous"
            && props["fill"] == "#10b981"
            && props["fill-opacity"] == 0.4
            && props["stroke"] == "#059669"
    }));
}

#[test]
fn small_sub_photo_aoi_restricts_grid_and_geometry_strictly_to_aoi() {
    let extent = RasterExtent {
        bounds: GeoBounds([0.0, 0.0, 8.0, 8.0]),
        width: 8,
        height: 8,
    };
    let small_aoi = [(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0), (1.0, 1.0)];
    let keep = polygon_pixel_mask(&extent, &small_aoi);
    let expected_aoi_pixels = keep.iter().filter(|&&inside| inside).count();
    assert_eq!(expected_aoi_pixels, 4);

    let canopy_data: Vec<u8> = keep.iter().map(|&inside| u8::from(inside)).collect();
    let canopy = BinaryMask {
        width: 8,
        height: 8,
        data: canopy_data,
    };
    let vari = vec![0.10; 64];
    let classes: Vec<u8> = keep
        .iter()
        .map(|&inside| if inside { 2 } else { 0 })
        .collect();
    let ctx = CanopyContext {
        canopy: &canopy,
        vari_grid: &vari,
        classes: &classes,
    };

    let single_cell = generate_zonation_with_aoi(&ctx, (1, Some(&keep))).expect("1x1 sub-photo");
    assert_eq!(single_cell.len(), 1);
    assert_eq!(single_cell[0].total_pixels, 4);
    let single_fc = zonation_geojson_with_aoi(&single_cell, (&extent, Some(&small_aoi)));
    let single_features = single_fc["features"].as_array().expect("single features");
    assert_eq!(single_features.len(), 1);
    assert_eq!(single_features[0]["properties"]["fill"], "#f59e0b");

    let sub_grid = generate_zonation_with_aoi(&ctx, (2, Some(&keep))).expect("2x2 sub-photo");
    assert_eq!(sub_grid.len(), 4);
    assert_eq!(
        sub_grid.iter().map(|c| c.total_pixels).sum::<usize>(),
        expected_aoi_pixels
    );
    let sub_fc = zonation_geojson_with_aoi(&sub_grid, (&extent, Some(&small_aoi)));
    let sub_features = sub_fc["features"].as_array().expect("sub-grid features");
    assert_eq!(sub_features.len(), 4);
    assert!(sub_features.iter().all(|feature| {
        feature["geometry"]["coordinates"][0]
            .as_array()
            .expect("ring")
            .iter()
            .all(|pt| {
                let lon = pt[0].as_f64().expect("lon");
                let lat = pt[1].as_f64().expect("lat");
                (1.0 - 1e-9..=3.0 + 1e-9).contains(&lon) && (1.0 - 1e-9..=3.0 + 1e-9).contains(&lat)
            })
    }));

    let outside_aoi = [(10.0, 10.0), (12.0, 10.0), (12.0, 12.0), (10.0, 12.0)];
    let empty_keep = polygon_pixel_mask(&extent, &outside_aoi);
    assert!(generate_zonation_with_aoi(&ctx, (2, Some(&empty_keep)))
        .expect("empty AOI")
        .is_empty());
    assert!(clip_ring_to_rect(&outside_aoi, [0.0, 0.0, 8.0, 8.0]).is_none());
}
