"""Chapters 12-14 and appendices: views, controllers, testing, function index, parameters."""

import manual_kit as mk
from common import H2, H3, P, cin, fn, src


# ---------------------------------------------------------------------------------------
def chapter_views():
    s = mk.chapter("12", "Views", "How a finished analysis is turned into the documents and images the "
                   "platform reads: result.yaml, GeoJSON layers, PNG overlays and the comparison panel.",
                   "Module 6 · views/")
    s += [
        P("The views are pure as well. Each takes a VegetationAnalysisOutput (or part of it) and returns a "
          "value: a " + cin("serde_json::Value") + ", an " + cin("RgbaImage") + " or a String. Writing that "
          "value to disk is left to the I/O adapter of chapter 13."),
        H2("result.yaml and the console: yaml_view.rs"),
    ]
    s += fn("ResultBuildSpec", ["pub struct ResultBuildSpec<'a> {", "    pub execution_id: &'a str,",
                                "    pub execution_time_ms: u64,", "    pub output: &'a VegetationAnalysisOutput,",
                                "    pub artifacts: Vec<ArtifactRecord>,", "}"],
            "Everything the result document needs, bundled into one argument.")
    s += fn("build_execution_result_value", "pub fn build_execution_result_value(spec: &ResultBuildSpec<'_>) -> Value",
            "Builds the document that becomes result.yaml, in the shape of the platform's "
            + cin("execution_result.schema.yaml") + ": execution_id, status, execution_time_ms, metrics, "
            "artifacts and error. The status is <i>success</i> when the output has no warnings and "
            "<i>warning</i> otherwise, in which case <i>error</i> carries the warnings joined by “; ”. "
            "Every real-valued metric is rounded with round6. Each artifact record becomes an entry keyed by "
            "its name with file_path, format and, if known, bounds (private helper artifact_entry_value).",
            "The metrics, in order: total_pixels, vegetation_pixels, vegetation_coverage_pct, mean_vari, "
            "mean_r/g/b, std_r/g/b, mean_hue_deg, mean_saturation, vigorous_pct, moderate_stress_pct, "
            "severe_stress_pct, dominant_condition, yellowing_pct, browning_pct, grid_cells, plots_analyzed, "
            "highest_plot_id and lowest_plot_id (Appendix B).")
    s += fn("failure_result", "pub fn failure_result(exec_id: &str, timing_and_error: (u64, &str)) -> Value",
            "The document written when a run fails: status <i>failure</i>, the elapsed time, empty metrics "
            "and artifacts, and the error message. The plugin manager reads it like any other result, so "
            "even a crash before the analysis leaves a readable explanation.")
    s += fn("healthcheck_payload", "pub fn healthcheck_payload(id_and_ver: (&str, &str)) -> Value",
            "The JSON printed by " + cin("main --healthcheck") + ": status healthy, the plugin id and version, "
            "runtime rust, and the crates it was built with marked available. Unlike the Module 7 and 8 "
            "plugins, Module 6 has no model weights or Python bridge whose absence could make it unhealthy: "
            "if the binary runs, it can analyse.")
    s += fn("format_progress_line", "pub fn format_progress_line(exec_id: &str, pct_and_stage: (u8, &str)) -> String",
            "One line of the Module 2 progress protocol, " + cin('PROGRESS: {"job_id":…,"percent":…,"stage":…}') +
            ", with the percentage capped at 100. The plugin manager reads these lines from stdout to move the "
            "progress bar in the task panel.")
    s += fn("ExperimentSummaryRow and format_summary_csv", ["impl ExperimentSummaryRow { pub fn from_output(output: &VegetationAnalysisOutput) -> Self }",
                                                            "pub fn format_summary_csv(rows: &[ExperimentSummaryRow]) -> String"],
            "Used only by the experiment binary. A row keeps eleven headline numbers of one image; "
            "format_summary_csv writes a header and one line per row, coverage and VARI to four decimals and "
            "the rest to two, ending with a newline.")
    s += [H2("Map layers: geojson_view.rs")]
    s += fn("cell_ring (private)", "fn cell_ring(cell: &GridCell, extent: &RasterExtent) -> Vec<Vec<f64>>",
            "Converts a cell's pixel rectangle to a closed ring of five [lon, lat] points by linear "
            "interpolation between the image bounds: longitude grows with x, latitude falls with y.")
    s += fn("zonation_geojson", "pub fn zonation_geojson(cells: &[GridCell], extent: &RasterExtent) -> Value",
            "A FeatureCollection with one Polygon per cell. Its properties: cell_id (\"r1c1\", one-based), row "
            "and col (zero-based), total_pixels, canopy_pixels, canopy_pct of the cell, the three class shares "
            "of the cell's canopy, dominant_condition and dominant_pct from cell_dominant.")
    s += fn("closed_geojson_ring (private)", "fn closed_geojson_ring(ring: &[(f64, f64)]) -> Vec<Vec<f64>>",
            "Repeats the first vertex at the end when the ring is not already closed, as GeoJSON requires.")
    s += fn("plots_geojson", "pub fn plots_geojson(plots: &[PlotResult], rings: &[PlotRingEntry]) -> Value",
            "A FeatureCollection with one Polygon per evaluated plot, its ring found by plot id, and the "
            "properties plot_id, total_pixels, canopy_pixels, mean_vari, the three class shares and "
            "dominant_condition.")
    s += [H2("Overlay images: raster_view.rs")]
    s += fn("condition_class_rgba", "pub const fn condition_class_rgba(class_code: u8) -> [u8; 4]",
            "The overlay colour of a class code: green, amber or red at alpha 210, and fully transparent for "
            "non-vegetation (the table in section 7.1). It is a const fn, so the palette is fixed at compile time.")
    s += fn("project_condition_rgba", "pub fn project_condition_rgba(output: &VegetationAnalysisOutput) -> Result<RgbaImage>",
            "Flat-maps every class code to its four bytes and builds an RgbaImage of the canopy's size. "
            "A buffer of the wrong length fails with “class map size does not match image size”.")
    s += fn("project_tinted_mask_rgba", "pub fn project_tinted_mask_rgba(mask: &BinaryMask, tint: [u8; 3]) -> Result<RgbaImage>",
            "The same for a symptom mask: active pixels in the tint at alpha 220, the rest transparent. "
            "Because the layers are transparent outside what they mark, the map can stack them over the "
            "orthophoto.")
    s += [H2("The comparison panel: panel_view.rs"),
          P("The experiment binary saves a 2400-pixel-wide comparison image of six panels (Figure 1.1). "
            "The renderer draws it without a graphics library: every pixel of the canvas is computed by a "
            "pure function of its coordinates, and text is drawn from an embedded 5 × 7 bitmap font.")]
    s.append(mk.table([
        ["Function", "Role"],
        [cin("render_multipanel_image(spec) -> Result<RgbImage>"), "Public entry. Rejects an empty image, builds the layout, then evaluates sample_canvas_pixel for every (y, x) of the canvas via cartesian."],
        [cin("build_panel_layout(output)"), "Fixed geometry: panels 700 px wide, height from the image's aspect ratio clamped to 360–620 px, three columns at x 40, 780 and 1520, two rows; the VARI colour bar; the legend box; every title and caption label."],
        [cin("sample_canvas_pixel(layout, (x, y))"), "Decides what lies at one canvas pixel, in priority order: text label, legend box, colour bar, a panel (border or image), else the background."],
        [cin("sample_panel_source_pixel(output, (panel, idx))"), "The colour of one image pixel in one of the six panels: original; canopy tinted green over greyscale; VARI on the colour scale from –0.1 to 0.45; class colours; yellowing or browning tinted over a darkened photograph."],
        [cin("rdylgn_color(t)"), "A five-stop red–yellow–green colour scale, linearly interpolated, for t in 0–1."],
        [cin("tint_pixel(rgb, accent)"), "30 % of the pixel plus 70 % of an accent colour."],
        [cin("sample_legend_box"), "The class legend in the lower left panel, with four swatches."],
        [cin("glyph_5x7(ch)") + ", " + cin("sample_labels_pixel") + ", " + cin("centered_label"), "The bitmap font: seven rows of five bits per character, sampled at a label's scale; labels are centred on a given x."],
    ], [4.6, 6.8]))
    s.append(mk.note("note", "Panels are filled by nearest-neighbour sampling: each panel pixel reads the source "
                     "pixel at the proportional position. The panel's second caption reads “Module 4 "
                     "Vegetation Canopy Mask” whatever the canopy source was; the experiment binary uses "
                     "the automatic filter unless it is run with --mask-source module4."))
    return s


# ---------------------------------------------------------------------------------------
def chapter_controllers():
    s = mk.chapter("13", "Controllers and Binaries", "The imperative shell: parsing the command line, "
                   "honouring the plugin contract, and every file the plugin reads or writes.",
                   "Module 6 · controllers/, bin/")
    s += [H2("Command line: cli_controller.rs"),
          P("The argument parsers are pure: they take the arguments as a slice of strings and return an "
            "enum, so they can be tested without starting a process.")]
    s += fn("flag_value", "pub fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str>",
            "The argument right after the first occurrence of a flag, or None if the flag is missing or last.")
    s += fn("parse_main_cli", "pub fn parse_main_cli(args: &[String]) -> MainCliAction",
            "--healthcheck anywhere wins and gives Healthcheck. Otherwise --input and --output together give "
            "Execute { input, output }. Anything else gives Help, which main prints before exiting with a "
            "failure code.")
    s += fn("parse_experiment_cli", "pub fn parse_experiment_cli(args: &[String]) -> Result<ExperimentCliAction>",
            "--help or -h gives Help. Otherwise it reads --images (optional), --out (default "
            "experiment_results) and --mask-source: \"auto\" uses the default colour filter, \"module4\" reads "
            "--method (default ExG) and --threshold, falling back to Module 4's own default threshold for "
            "that method. A --threshold that is not a number, or any other mask source, is an error; the "
            "experiment binary does not accept \"file\".")
    s += [H2("The plugin contract: plugin_controller.rs")]
    s += fn("healthcheck_info", "pub fn healthcheck_info() -> Value",
            "Reads the plugin id and version with load_manifest_metadata and passes them to "
            "healthcheck_payload.")
    s += fn("emit_progress (private)", "fn emit_progress(exec_id: &str, pct_and_stage: (u8, &str))",
            "Prints one format_progress_line to stdout. The five stages are loading_image (10), "
            "isolating_canopy (25), analyzing_condition (55), writing_artifacts (85) and completed (100).")
    s += fn("execute_payload", "pub fn execute_payload(payload: &Value, out_and_start: (&Path, Instant)) -> Result<Value>",
            "The run itself (section 2.4 lists its steps). Three details matter when reading it:")
    s += mk.bullets([
        "<b>Validation before work.</b> " + cin("validate_parameters(MANIFEST_YAML, parameters)") + " checks "
        "every declared number, select and boolean against the manifest embedded at build time, before "
        "the image is even opened. A bad value fails the run with all problems listed together.",
        "<b>A plot error is not fatal.</b> If parse_plot_requests fails, the run continues without plots "
        "and the message is appended to the pipeline's warnings, using struct update syntax "
        "(" + cin("VegetationAnalysisOutput { warnings, ..analyzed }") + ") rather than mutation.",
        "<b>The image name</b> is the file name of target.image_path, falling back to the path as given.",
    ])
    s += fn("run_analysis", "pub fn run_analysis(input_path: &str, output_path: &str) -> i32",
            "The boundary between the run and the process. It reads the payload, executes it and writes "
            "result.yaml, printing “Analysis completed successfully in N ms” and returning 0. On any "
            "error it writes failure_result (with the payload's execution_id if the payload could be read, "
            "else “unknown”), prints “Analysis failed: …” to stderr and returns 1. A failure "
            "to write result.yaml itself also returns 1.")
    s += [H2("Disk I/O: io_adapter.rs")]
    s.append(mk.table([
        ["Function", "What it reads or writes"],
        [cin("load_raw_image(path)"), "The image through " + cin("rgb_vegetation::load_image") + ", which runs the shared JPEG integrity check first; an image with zero width or height is rejected."],
        [cin("load_mask_file(path)"), "A mask PNG converted to 8-bit grey; any value above 0 is canopy. A missing file is FileNotFound."],
        [cin("resolve_canopy_from_source(raw, source)"), "Dispatches on CanopyMaskSource: detect_canopy_module4; normalize_rgb then detect_canopy_chromatic; or load_mask_file then validate_mask_dimensions."],
        [cin("read_yaml_payload(path)"), "The payload, with a UTF-8 byte-order mark stripped; it must parse and be a mapping."],
        [cin("write_yaml_file") + ", " + cin("write_json_file"), "result.yaml and pretty-printed GeoJSON, creating parent folders first (ensure_parent_dir)."],
        [cin("write_condition_png") + ", " + cin("write_mask_png"), "The class map and a tinted symptom mask as RGBA PNG (MaskPngSpec bundles path and tint)."],
        [cin("write_plugin_artifacts(output, ctx)"), "The run's outputs, named after the execution id: condition_map, yellowing_mask and browning_mask PNG always; condition_zonation GeoJSON when bounds exist; plot_condition GeoJSON when bounds exist and at least one plot was evaluated. Returns one ArtifactRecord per file."],
        [cin("resolve_output_dir(payload, output_path)"), "payload.output_dir if it is set, not the schema placeholder starting with /absolute/, and can be created; otherwise the folder of result.yaml."],
        [cin("load_manifest_metadata()"), "Plugin id and version from plugin.yaml found next to the working directory, next to the executable, or in the crate folder; else the crate name and version."],
        [cin("discover_image_assets(root)"), "Experiment only: every .jpg, .jpeg, .png, .webp, .tif and .tiff below root, skipping .git, target, bin, experiment_results, __pycache__ and files named *_vegetation_mask*, sorted by path."],
        [cin("resolve_default_images_dir(explicit)"), "Experiment only: --images, else the first existing folder of assets, ../Module-6-Experiment/assets, ../../Module-6-Experiment/assets, ../../test-data."],
        [cin("generate_multipanel_visualization") + ", " + cin("write_summary_csv"), "Experiment only: <i>stem</i>_module6_analysis.png and module6_experiment_summary.csv."],
    ], [4.4, 7.0]))
    s += [H2("The binaries"),
          H3("main.rs"),
          P("Thirty lines: collect the arguments, match on parse_main_cli, and either print the healthcheck "
            "JSON (exit 0), run run_analysis (its return value is the exit code) or print the usage text "
            "(exit 1)."),
          H3("experiment.rs"),
          P("A batch runner for evaluating the method on many photographs at once, outside the platform. "
            "For each image found under --images, " + cin("process_single_asset") + " loads it, builds the "
            "canopy from the chosen source, runs analyze_vegetation_scene with the default PipelineConfig "
            "and no georeference, and writes the panel, the condition map and both symptom masks. "
            + cin("run_batch") + " prints a per-image block and a summary table and writes the CSV. "
            "Processing stops at the first image that fails."),
          mk.code(["cargo run --release --bin experiment -- --images <folder> --out <folder>",
                   "                                       [--mask-source auto|module4] [--method ExG|ExR|VARI] [--threshold 0.10]"])]
    return s


# ---------------------------------------------------------------------------------------
SAMPLE_RESULT = [
    "execution_id: exec_demo_m6",
    "status: success",
    "execution_time_ms: 1678",
    "metrics:",
    "  total_pixels: 10544352",
    "  vegetation_pixels: 5162238",
    "  vegetation_coverage_pct: 48.957375",
    "  mean_vari: 0.154319",
    "  mean_r: 0.300662          std_r: 0.096793",
    "  mean_g: 0.352907          std_g: 0.085117",
    "  mean_b: 0.254431          std_b: 0.073271",
    "  mean_hue_deg: 96.003569",
    "  mean_saturation: 0.17469",
    "  vigorous_pct: 19.694966",
    "  moderate_stress_pct: 58.377975",
    "  severe_stress_pct: 21.92706",
    "  dominant_condition: moderate_stress",
    "  yellowing_pct: 5.081226",
    "  browning_pct: 12.714544",
    "  grid_cells: 16",
    "  plots_analyzed: 2",
    "  highest_plot_id: South",
    "  lowest_plot_id: North",
    "artifacts:  condition_map, yellowing_mask, browning_mask,",
    "            condition_zonation, plot_condition   (file_path, format, bounds)",
    "error: null",
]


def chapter_testing():
    s = mk.chapter("14", "Testing and Verification", "How the code is tested, how to run the tests, and a "
                   "worked run that ties the numbers in this guidebook together.", "Module 6 · tests/")
    s += [
        H2("Running the tests"),
        P("From the plugin folder:"),
        mk.code(["cargo test --manifest-path plugins/vegetation_condition_analysis/Cargo.toml",
                 "cargo clippy --manifest-path plugins/vegetation_condition_analysis/Cargo.toml --all-targets",
                 "cargo doc --manifest-path plugins/vegetation_condition_analysis/Cargo.toml --open"]),
        P("On the commit this guidebook describes, " + cin("cargo test") + " runs 112 tests, all passing: 19 "
          "unit tests inside " + src("contract_check.rs") + ", 25 integration tests in six files, and 68 "
          "doctests, one or more per public function. Plugin crates are not built by the project's CI, so "
          "run them yourself after any change."),
        mk.table([
            ["Integration test file", "Tests", "What it checks"],
            [cin("adapter_and_spectral_tests.rs"), "5", "RGB normalisation round trip, the chromatic canopy filter, the VARI grid and canopy mean, population standard deviation and the zero result for an empty canopy"],
            [cin("condition_and_stress_tests.rs"), "4", "Class boundaries at exactly 0.25 and 0.05, the dominant class and \"none\", yellowing rejecting grey, browning ignoring background"],
            [cin("utils_and_color_tests.rs"), "6", "HSL of pure green and grey, the HSL round trip, pixel indices at their limits, rounding and division by zero, every parameter parser with good and bad input"],
            [cin("spatial_and_zonation_tests.rs"), "4", "Ray casting and the pixel selector, zonation covering each pixel exactly once and rejecting bad grid sizes, plot evaluation and descending ranking"],
            [cin("pipeline_and_views_tests.rs"), "2", "A full pipeline with an AOI and ranked plots that leaves its input unchanged; GeoJSON, healthcheck and progress formats"],
            [cin("yaml_contract_integration_tests.rs"), "4", "plugin.yaml present with no manifest.json and valid layer types, both CLI parsers, and a missing payload producing a failure result.yaml"],
        ], [4.2, 1.0, 6.2]),
        H2("A worked run"),
        P("The figures of this guidebook come from two runs on the same 3976 × 2652 photograph. The "
          "experiment binary produced the panel of Figure 1.1. The plugin binary was then given a "
          "payload with the automatic canopy filter, grid_size 4, an explicit image_bounds and two plots, "
          "North and South, each covering half the image:"),
        mk.code(["bin/main --input payload.yaml --output result.yaml",
                 'PROGRESS: {"job_id":"exec_demo_m6","percent":10,"stage":"loading_image"}',
                 "  … 25 isolating_canopy · 55 analyzing_condition · 85 writing_artifacts …",
                 'PROGRESS: {"job_id":"exec_demo_m6","percent":100,"stage":"completed"}',
                 "Analysis completed successfully in 1678ms"]),
        P("The result, with the five artifact entries shortened to one line:"),
        mk.code(SAMPLE_RESULT),
        P("Each figure can be traced to a function of this guidebook: 48.96 % of the pixels passed "
          "is_active_canopy_pixel (section 5.3); their mean VARI is 0.154, between the two thresholds, which "
          "is why moderate stress dominates (sections 6.1 and 7.1); 16 grid cells come from grid_size 4 "
          "(section 10.1); and South ranks above North by 0.160 to 0.149 (section 10.2). The status is "
          "<i>success</i> because the image was georeferenced and both plots overlapped it, so no warning "
          "was raised."),
    ]
    s.append(mk.note("tip", "To try a change to a threshold without the desktop application, copy the payload "
                     "above, edit its parameters and run the release binary on it. result.yaml and the PNG "
                     "layers appear in output_dir; the PNGs can be opened over the photograph in any image "
                     "editor, since they have the same size and are transparent outside what they mark."))
    return s


# ---------------------------------------------------------------------------------------
INDEX = [
    # (function, file, layer, section)
    ("analyze_color_characteristics", "domain/spectral.rs", "M6.2", "6.2"),
    ("analyze_vegetation_scene", "domain/pipeline.rs", "pipeline", "11.1"),
    ("aoi_ring", "utils/params.rs", "utils", "4.4"),
    ("apply_aoi_selector", "domain/adapter.rs", "canopy", "5.5"),
    ("bounds_from_aoi", "domain/georef.rs", "georef", "9.1"),
    ("bounds_from_geometry", "domain/georef.rs", "georef", "9.1"),
    ("bounds_from_gps_metadata", "domain/georef.rs", "georef", "9.1"),
    ("build_execution_result_value", "views/yaml_view.rs", "views", "12.1"),
    ("calculate_green_intensity", "domain/greenness.rs", "M6.1", "6.1"),
    ("calculate_mean_canopy_vari", "domain/greenness.rs", "M6.1", "6.1"),
    ("calculate_vari_grid", "domain/greenness.rs", "M6.1", "6.1"),
    ("canopy_hit_percentage", "utils/math.rs", "utils", "4.1"),
    ("cartesian", "utils/grid.rs", "utils", "4.3"),
    ("cell_dominant", "domain/zonation.rs", "M6.6", "10.1"),
    ("classify_condition_grid", "domain/condition.rs", "M6.3", "7.1"),
    ("classify_vegetation_condition", "domain/condition.rs", "M6.3", "7.1"),
    ("compare_plots", "domain/zonation.rs", "M6.7", "10.2"),
    ("condition_class_rgba", "views/raster_view.rs", "views", "12.3"),
    ("denormalize_rgb", "domain/adapter.rs", "canopy", "5.2"),
    ("detect_browning", "domain/browning.rs", "M6.5", "8.2"),
    ("detect_canopy_chromatic", "domain/adapter.rs", "canopy", "5.3"),
    ("detect_canopy_module4", "domain/adapter.rs", "canopy", "5.4"),
    ("detect_yellowing", "domain/yellowing.rs", "M6.4", "8.1"),
    ("dominant_condition", "domain/condition.rs", "M6.3", "7.1"),
    ("evaluate_all_plots", "domain/pipeline.rs", "pipeline", "11.2"),
    ("evaluate_plot", "domain/zonation.rs", "M6.7", "10.2"),
    ("execute_payload", "controllers/plugin_controller.rs", "controller", "13.2"),
    ("failure_result", "views/yaml_view.rs", "views", "12.1"),
    ("flag_value", "controllers/cli_controller.rs", "controller", "13.1"),
    ("format_progress_line", "views/yaml_view.rs", "views", "12.1"),
    ("format_summary_csv", "views/yaml_view.rs", "views", "12.1"),
    ("generate_zonation", "domain/zonation.rs", "M6.6", "10.1"),
    ("healthcheck_info", "controllers/plugin_controller.rs", "controller", "13.2"),
    ("healthcheck_payload", "views/yaml_view.rs", "views", "12.1"),
    ("hsl_to_rgb", "utils/color.rs", "utils", "4.2"),
    ("is_active_canopy_pixel", "domain/adapter.rs", "canopy", "5.3"),
    ("load_mask_file", "controllers/io_adapter.rs", "controller", "13.3"),
    ("load_raw_image", "controllers/io_adapter.rs", "controller", "13.3"),
    ("make_browning_predicate", "domain/browning.rs", "M6.5", "8.2"),
    ("make_condition_classifier", "domain/condition.rs", "M6.3", "7.1"),
    ("make_yellowing_predicate", "domain/yellowing.rs", "M6.4", "8.1"),
    ("normalize_rgb", "domain/adapter.rs", "canopy", "5.2"),
    ("number_param", "utils/params.rs", "utils", "4.4"),
    ("parse_bounds_override", "utils/params.rs", "utils", "4.4"),
    ("parse_canopy_source", "utils/params.rs", "utils", "4.4"),
    ("parse_experiment_cli", "controllers/cli_controller.rs", "controller", "13.1"),
    ("parse_main_cli", "controllers/cli_controller.rs", "controller", "13.1"),
    ("parse_pipeline_config", "utils/params.rs", "utils", "4.4"),
    ("parse_plot_requests", "utils/params.rs", "utils", "4.4"),
    ("pixel_brightness", "utils/color.rs", "utils", "4.2"),
    ("pixel_chromatic_exg", "utils/color.rs", "utils", "4.2"),
    ("pixel_rbvi", "utils/color.rs", "utils", "4.2"),
    ("pixel_vari", "utils/color.rs", "utils", "4.2"),
    ("plots_geojson", "views/geojson_view.rs", "views", "12.2"),
    ("point_in_polygon", "domain/georef.rs", "georef", "9.2"),
    ("polygon_pixel_mask", "domain/georef.rs", "georef", "9.2"),
    ("project_condition_rgba", "views/raster_view.rs", "views", "12.3"),
    ("project_tinted_mask_rgba", "views/raster_view.rs", "views", "12.3"),
    ("rank_plots_descending", "domain/zonation.rs", "M6.7", "10.2"),
    ("read_yaml_payload", "controllers/io_adapter.rs", "controller", "13.3"),
    ("render_multipanel_image", "views/panel_view.rs", "views", "12.4"),
    ("resolve_bounds", "domain/georef.rs", "georef", "9.1"),
    ("resolve_canopy_from_source", "controllers/io_adapter.rs", "controller", "13.3"),
    ("resolve_gsd", "domain/georef.rs", "georef", "9.1"),
    ("rgb_to_hsl", "utils/color.rs", "utils", "4.2"),
    ("round6", "utils/math.rs", "utils", "4.1"),
    ("round_decimals", "utils/math.rs", "utils", "4.1"),
    ("run_analysis", "controllers/plugin_controller.rs", "controller", "13.2"),
    ("safe_pct_round6", "utils/math.rs", "utils", "4.1"),
    ("safe_percentage", "utils/math.rs", "utils", "4.1"),
    ("sortable_f64_key", "utils/math.rs", "utils", "4.1"),
    ("stats_from_accumulator", "domain/condition.rs", "M6.3", "7.1"),
    ("summarize_condition_stats", "domain/condition.rs", "M6.3", "7.1"),
    ("summarize_module4_metrics", "domain/adapter.rs", "canopy", "5.4"),
    ("validate_mask_dimensions", "domain/adapter.rs", "canopy", "5.5"),
    ("write_plugin_artifacts", "controllers/io_adapter.rs", "controller", "13.3"),
    ("zonation_geojson", "views/geojson_view.rs", "views", "12.2"),
]

PARAMS = [
    ["Parameter", "Default", "Range or options", "Read by"],
    ["mask_source", "auto", "auto, module4, file", "parse_canopy_source"],
    ["module4_method", "ExG", "ExG, ExR, VARI", "parse_canopy_source"],
    ["module4_threshold", "0.1", "0–1", "parse_canopy_source"],
    ["mask_path", "(empty)", "path to a PNG", "parse_canopy_source"],
    ["exg_threshold", "0.04", "0–1", "parse_canopy_source"],
    ["min_brightness", "0.08", "0–1, below max_brightness", "parse_canopy_source"],
    ["max_brightness", "0.95", "0–1", "parse_canopy_source"],
    ["threshold_vigorous", "0.25", "–1 to 1", "parse_pipeline_config"],
    ["threshold_moderate", "0.05", "–1 to 1, not above vigorous", "parse_pipeline_config"],
    ["yellowing_hue_min", "50", "0–360, not above hue_max", "parse_pipeline_config"],
    ["yellowing_hue_max", "75", "0–360", "parse_pipeline_config"],
    ["yellowing_sat_min", "0.2", "0–1", "parse_pipeline_config"],
    ["browning_min_rbvi", "0.15", "–1 to 1", "parse_pipeline_config"],
    ["browning_r_g_ratio", "0.9", "0–3", "parse_pipeline_config"],
    ["grid_size", "4", "1–32", "parse_pipeline_config"],
    ["plots", "(empty)", "JSON array of {plot_id, polygon}", "parse_plot_requests"],
    ["image_bounds", "(injected)", "[min_lon, min_lat, max_lon, max_lat]", "parse_bounds_override"],
]


def appendices():
    s = mk.chapter("A", "Function Index", "Every public function of the library, and the private helpers "
                   "described in this guidebook, with the file and section that explain them.", "Appendix")
    rows = [["Function", "File (under src/)", "Part", "Section"]]
    rows += [[cin(f), cin(p), part, sec] for f, p, part, sec in INDEX]
    s.append(mk.table(rows, [4.6, 4.4, 1.4, 1.0]))
    s += mk.chapter("B", "Parameters and Metrics", "The parameters accepted in payload.yaml and the metrics "
                    "returned in result.yaml.", "Appendix")
    s += [H2("Parameters"),
          P("Declared in " + cin("plugin.yaml") + " and checked by the contract check before parsing. "
            "image_bounds is not declared in the manifest: Modules 3 and 9 add it when they run the plugin "
            "on a georeferenced image, and undeclared keys pass the check untouched."),
          mk.table([[c if i == 0 else (cin(c) if j in (0, 3) else c) for j, c in enumerate(r)] for i, r in enumerate(PARAMS)],
                   [3.2, 1.7, 3.8, 3.0]),
          H2("Metrics in result.yaml"),
          mk.table([
              ["Metric", "Meaning", "Computed in"],
              [cin("total_pixels"), "Pixels analysed: the AOI's pixels, or the whole image", "11.1"],
              [cin("vegetation_pixels") + ", " + cin("vegetation_coverage_pct"), "Canopy pixels and their share of total_pixels", "7.1, 11.1"],
              [cin("mean_vari"), "Mean VARI of the canopy", "6.1"],
              [cin("mean_r/g/b") + ", " + cin("std_r/g/b"), "Channel means and population deviations, 0–1", "6.2"],
              [cin("mean_hue_deg") + ", " + cin("mean_saturation"), "Mean canopy hue (degrees) and saturation", "6.2"],
              [cin("vigorous_pct") + ", " + cin("moderate_stress_pct") + ", " + cin("severe_stress_pct"), "Class shares of the canopy", "7.1"],
              [cin("dominant_condition"), "vigorous, moderate_stress, severe_stress or none", "7.1"],
              [cin("yellowing_pct") + ", " + cin("browning_pct"), "Symptom shares of the canopy", "8.1, 8.2"],
              [cin("grid_cells"), "Number of zonation cells, grid_size²", "10.1"],
              [cin("plots_analyzed"), "Plots that overlapped the image", "11.2"],
              [cin("highest_plot_id") + ", " + cin("lowest_plot_id"), "Plots with the highest and lowest mean VARI, or null", "10.2"],
          ], [4.6, 5.4, 1.4])]
    return s
