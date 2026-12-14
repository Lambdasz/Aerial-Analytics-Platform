use vegetation_condition::domain::analyze_vegetation_scene;
use vegetation_condition::models::{
    AnalysisInput, BinaryMask, GeoBounds, GridCell, PipelineConfig, PlotRequest, RasterExtent,
};
use vegetation_condition::views::{
    build_execution_result_value, condition_style, failure_result, format_progress_line,
    format_summary_csv, healthcheck_payload, plots_geojson, project_condition_rgba,
    project_tinted_mask_rgba, render_multipanel_image, zonation_geojson, ExperimentSummaryRow,
    PanelRenderSpec, ResultBuildSpec,
};

#[test]
fn pipeline_evaluates_aoi_and_ranks_plots_without_mutation() {
    let raw = rgb_vegetation::RgbArray {
        width: 4,
        height: 4,
        pixels: (0..16)
            .map(|i| {
                if i < 4 {
                    [20.0, 220.0, 20.0]
                } else {
                    [90.0, 140.0, 20.0]
                }
            })
            .collect(),
    };
    let canopy = BinaryMask {
        width: 4,
        height: 4,
        data: vec![1; 16],
    };
    let cfg = PipelineConfig {
        grid_size: 2,
        ..PipelineConfig::canonical()
    };
    let bounds = GeoBounds([0.0, 0.0, 4.0, 4.0]);
    let plots = vec![
        PlotRequest {
            plot_id: "Top".into(),
            ring: vec![(0.0, 3.0), (4.0, 3.0), (4.0, 4.0), (0.0, 4.0)],
        },
        PlotRequest {
            plot_id: "Bottom".into(),
            ring: vec![(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (0.0, 1.0)],
        },
    ];
    let aoi_full = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];

    let out = analyze_vegetation_scene(&AnalysisInput {
        image_name: "scene.png",
        raw_rgb: &raw,
        canopy: &canopy,
        config: &cfg,
        bounds: Some(bounds),
        aoi_ring: Some(&aoi_full),
        plot_requests: &plots,
    })
    .expect("scene analysis");

    assert_eq!(out.total_pixels, 16);
    assert_eq!(out.plots.len(), 2);
    assert_eq!(out.highest_plot_id.as_deref(), Some("Top"));
    assert_eq!(out.lowest_plot_id.as_deref(), Some("Bottom"));

    let result_val = build_execution_result_value(&ResultBuildSpec {
        execution_id: "exec_test",
        execution_time_ms: 42,
        output: &out,
        artifacts: vec![],
    });
    assert_eq!(result_val["status"], "success");
    assert_eq!(result_val["metrics"]["grid_cells"], 4);

    let rgba = project_condition_rgba(&out).expect("condition rgba");
    assert_eq!(rgba.dimensions(), (4, 4));
    let mask_rgba =
        project_tinted_mask_rgba(&out.yellowing_mask, [240, 200, 40]).expect("mask rgba");
    assert_eq!(mask_rgba.dimensions(), (4, 4));

    let panel = render_multipanel_image(&PanelRenderSpec { output: &out }).expect("panel render");
    assert_eq!(panel.width(), 2400);

    let row = ExperimentSummaryRow::from_output(&out);
    let csv = format_summary_csv(&[row]);
    assert!(csv.starts_with("image_name,total_pixels,"));
    assert!(csv.contains("scene.png"));
}

#[test]
fn geojson_healthcheck_and_progress_views_follow_platform_contracts() {
    let cell = GridCell {
        row: 0,
        col: 1,
        x0: 2,
        y0: 0,
        x1: 4,
        y1: 2,
        canopy_pixels: 4,
        total_pixels: 4,
        vigorous: 3,
        moderate: 1,
        severe: 0,
    };
    let extent = RasterExtent {
        bounds: GeoBounds([10.0, 20.0, 14.0, 24.0]),
        width: 4,
        height: 4,
    };
    let zonation_fc = zonation_geojson(
        &[
            cell,
            GridCell {
                row: 1,
                col: 1,
                x0: 2,
                y0: 2,
                x1: 4,
                y1: 4,
                canopy_pixels: 0,
                total_pixels: 0,
                vigorous: 0,
                moderate: 0,
                severe: 0,
            },
        ],
        &extent,
    );
    assert_eq!(
        zonation_fc["features"].as_array().expect("features").len(),
        1
    );
    assert_eq!(zonation_fc["features"][0]["properties"]["cell_id"], "r1c2");
    assert_eq!(
        zonation_fc["features"][0]["properties"]["dominant_condition"],
        "vigorous"
    );
    assert_eq!(
        zonation_fc["features"][0]["properties"]["condition_class"],
        "vigorous"
    );
    assert_eq!(zonation_fc["features"][0]["properties"]["fill"], "#10b981");
    assert_eq!(
        zonation_fc["features"][0]["properties"]["fill-opacity"],
        0.4
    );
    assert_eq!(
        zonation_fc["features"][0]["properties"]["stroke"],
        "#059669"
    );
    assert_eq!(condition_style("moderate_stress").fill, "#f59e0b");
    assert_eq!(condition_style("severe_stress").fill, "#ef4444");
    assert_eq!(condition_style("none").fill, "#9ca3af");

    let plot = vegetation_condition::models::PlotResult {
        plot_id: "A".into(),
        canopy_pixels: 4,
        total_pixels: 8,
        mean_vari: 0.3,
        vigorous_pct: 75.0,
        moderate_pct: 25.0,
        severe_pct: 0.0,
        dominant_condition: "vigorous".into(),
    };
    let plots_fc = plots_geojson(
        &[plot],
        &[("A".into(), vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)])],
    );
    let ring = plots_fc["features"][0]["geometry"]["coordinates"][0]
        .as_array()
        .expect("ring coordinates");
    assert_eq!(ring.len(), 4);
    assert_eq!(ring.first(), ring.last());

    let hc = healthcheck_payload(("vegetation-condition-analysis", "1.0.0"));
    assert_eq!(hc["status"], "healthy");
    assert_eq!(hc["dependencies"]["serde_yaml"], "available");

    let fail = failure_result("exec_err", (15, "boom"));
    assert_eq!(fail["status"], "failure");
    assert_eq!(fail["error"], "boom");

    let progress = format_progress_line("exec_1", (55, "analyzing_condition"));
    assert!(progress.starts_with("PROGRESS: "));
}
