"""Part III: Modules 7-11, cross-module flow, verification, appendices."""

import manual_kit as mk
from diagrams import data_flow_diagram, use_case_diagram

H2, H3, P, ui = mk.H2, mk.H3, mk.P, mk.ui
code = mk.code
_raw = getattr(mk, "code_inline")


def cin(t):
    """Inline code with ReportLab-unsafe characters escaped."""
    return _raw(t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


def chapter_module7():
    story = mk.chapter(
        "13", "Tree Detection and Counting",
        "Individual crowns from aerial photography, counted with confidence, located on the map and "
        "expressed as density — the one plugin that needs a trained model.",
        "Module 7 · Tree detection and counting")

    story += [H2("What it does")]
    story += [P(
        "The plugin detects individual trees or tree crowns, counts them, filters the list by "
        "confidence, returns each detection's location, and derives a density. It supports counting "
        "inside a plot by intersecting detections with a boundary, and it produces an overlay image "
        "with a box drawn around every accepted crown so a user can inspect what was found before "
        "trusting the number.")]
    story += [P(
        "Nothing in Module 7 is approximate geometry: the detections come from DeepForest, a "
        "pre-trained RetinaNet model for airborne tree crowns. The plugin can also run a "
        "<i>stub</i> detector that returns a fixed result, which exists so the pipeline, the "
        "interface and the reporting can be developed and demonstrated without a model present — and "
        "which is reported as a stub, never as a detection.")]

    story += [H2("How the model is reached")]
    story += [P(
        "The plugin is a Rust binary. DeepForest is Python. The binary therefore starts " +
        cin("bridge/deepforest_bridge.py") + " as its own child process for inference and treats it "
        "as an implementation detail of the detector: the bridge reads the image path and the "
        "confidence threshold, runs the model, and writes detections back as JSON. The platform's "
        "supervisor never sees the bridge; it sees one plugin process and its progress lines, which "
        "is exactly the isolation the brief asks for.")]
    story += [mk.table([
        ["Item", "Value"],
        ["Crate", cin("plugins/tree_detection/")],
        ["Entrypoint", cin("bin/main") + " built from " + cin("src/main.rs")],
        ["Detectors", cin("deepforest") + " (pre-trained, optional fine-tuned checkpoint), " +
         cin("stub")],
        ["Bridge", cin("bridge/deepforest_bridge.py") + ", started as a child process"],
        ["Python needs", "The plugin's own " + cin("requirements.txt") + "; without it only the stub "
         "runs"],
        ["Health check", "Reports unhealthy when DeepForest is not importable, naming the missing "
         "piece"],
    ], [18, 82])]

    story += [H2("Parameters")]
    story += [mk.table([
        ["Parameter", "Meaning"],
        [cin("detector"), cin("deepforest") + " or " + cin("stub")],
        [cin("confidence_threshold"), "Predictions below this score are dropped before counting"],
        [cin("iou_threshold"), "Overlap threshold used when predictions are merged"],
        [cin("model_path"), "Optional fine-tuned checkpoint; empty uses the pre-trained model"],
        [cin("gsd_cm"), "Ground sample distance in centimetres per pixel, needed for density"],
        [cin("density_unit"), "Area unit for density, for example per hectare"],
    ], [24, 76])]
    story += [P(
        "Confidence filtering is the parameter that changes a number most. A low threshold finds "
        "small crowns and also finds bushes, shadows and roof corners; a high one misses the trees "
        "the analyst cares about. Because a run stores its threshold, two counts are comparable only "
        "when the threshold matches, and the dashboard does not compare across thresholds on its "
        "own.")]

    story += [H2("Outputs")]
    story += mk.bullets([
        "A count, and the same count per plot when plots are supplied.",
        "A detection list with pixel and geographic coordinates and a confidence each.",
        "Density, when a GSD and a density unit are given; absent otherwise.",
        "A PNG overlay with crown boxes, used by the result view and by exports.",
    ])
    story += [H2("Status and limits")]
    story += mk.bullets([
        "All eight brief features are implemented in Rust around the detector interface; a mock demo "
        "plugin (" + cin("tree-canopy-density") + ") demonstrates the pipeline with fixed values and "
        "is discovered disabled.",
        "The pre-trained model is general-purpose. It was not trained on the project's study area, "
        "and no accuracy figure is claimed here; a defensible count needs a labelled sample and a "
        "stated precision and recall.",
        "Detection review is inspection, not correction: the overlay can be examined and a detection "
        "list exported, but there is no editing of individual detections in the interface.",
        "The bridge makes the plugin the slowest of the five; it is also the only one whose health "
        "depends on a Python environment rather than on a file.",
    ])
    return story


def chapter_module8():
    story = mk.chapter(
        "14", "RGB Land-Cover Classification",
        "Five classes from visible colour with a segmentation model behind an optional build feature: "
        "the most ambitious plugin and the least finished.",
        "Module 8 · RGB land-cover classification")

    story += [H2("What it does")]
    story += [P(
        "The plugin classifies visible land cover into vegetation, bare soil, water, built area and an "
        "other class, then reports the area and share of each, with per-plot composition and boundary "
        "vectors the map can draw. It is the only analysis plugin whose core is a segmentation model "
        "rather than an index, and therefore the only one whose usefulness depends on trained weights.")]
    story += [H2("How it is built")]
    story += [mk.table([
        ["Item", "Value"],
        ["Crate", cin("plugins/rgb-landcover-classification/")],
        ["Structure", "Functional core in " + cin("src/lib.rs") + ", imperative shell in " +
         cin("src/main.rs")],
        ["Model", "DeepLabV3+ through ONNX Runtime (" + cin("ort") + "), behind the optional " +
         cin("onnx") + " cargo feature"],
        ["Entrypoint", cin("bin/rgb-landcover-classification")],
        ["CLI", cin("--healthcheck") + ", " + cin("--validate-parameters <yaml>") + ", " +
         cin("--input") + " / " + cin("--output")],
        ["Earlier work", cin("main.py") + ", " + cin("train.py") + ", " + cin("export_onnx.py") +
         " — the Python implementation and the training and export tooling"],
    ], [18, 82])]
    story += [P(
        "Inference is tiled rather than whole-frame, because a 4000-pixel orthophoto does not fit a "
        "model's input in one pass and because a tiled result can be streamed. " + cin("tile_size") +
        " and " + cin("tile_overlap") + " control the grid, and the overlap exists so that a class "
        "boundary falling on a tile edge is still classified from both sides. The output is stitched "
        "back into one mask, optionally refined by spectral rules, then measured.")]

    story += [H2("Parameters")]
    story += [mk.table([
        ["Parameter", "Meaning"],
        [cin("backbone"), "Model backbone name, as the exporter recorded it"],
        [cin("weights_path"), "Path to the " + cin(".onnx") + " weights"],
        [cin("min_confidence"), "Per-pixel acceptance threshold for a class"],
        [cin("gsd_m_per_px"), "Ground sample distance, used for class areas"],
        [cin("classes_json"), "Class definitions: names, colours, and any project-specific labels"],
        [cin("plots_json"), "Plot boundaries to evaluate composition against"],
        [cin("tile_size") + ", " + cin("tile_overlap"), "Tiling geometry"],
        [cin("grid_rows") + ", " + cin("grid_cols"), "Zonation grid for the class map"],
        [cin("spectral_refinement"), "Whether an index rule may correct ambiguous pixels"],
        [cin("image_bounds"), "Geographic bounds, injected by the platform rather than typed by the "
         "user"],
    ], [26, 74])]
    story += [P(
        "Custom class definitions are what the brief calls project-defined categories. They are data, "
        "not code: a class set is a JSON document, so two projects can classify the same imagery into "
        "different vocabularies without a rebuild — provided the model has a head for those classes, "
        "which is the honest constraint behind the feature.")]

    story += [H2("Status and limits")]
    story += [P(
        "Everything around the model is implemented: tiled inference, AOI masking, GSD resolution, "
        "per-class statistics, boundary vectors and per-plot analysis. The weights are <b>not "
        "trained</b>. Without them, and without a build carrying " + cin("--features onnx") + ", the "
        "binary writes a structured failure and " + cin("--healthcheck") + " answers unhealthy with "
        "the reason. The plugin therefore appears in the manager, validates its parameters, and "
        "declines to produce analysis — which is the correct behaviour for an unfinished model and "
        "the reason section 5.3 insists health checks tell the truth.")]
    story += mk.bullets([
        "The training and ONNX-export tooling is in the crate, so the remaining work is data, not "
        "architecture.",
        "Area figures inherit the accuracy of the GSD; shares do not, which is why both are reported.",
        "Spectral refinement can only correct pixels the model was unsure about; it is not an "
        "independent classifier.",
    ])
    return story


def chapter_module9():
    story = mk.chapter(
        "15", "Area and Plot Analytics",
        "Named boundaries, geodesic measurement, one indicator table, and the comparison and ranking "
        "that turn plugin runs into a decision.",
        "Module 9 · Area and plot analytics")

    story += [H2("What it does")]
    story += [P(
        "A plot is a named polygon with an owner project, an optional session, a geometry and two "
        "geodesic measurements computed on write: area in square metres and perimeter in metres. On "
        "top of that the module keeps the latest value of every indicator every plugin has produced "
        "for that plot, aggregates them into statistics, ranks the plots by any indicator and "
        "produces a per-plot summary.")]

    story += [H2("Where a plot comes from")]
    story += mk.bullets([
        "<b>Promotion from an area of interest.</b> An AOI drawn in the Map Explorer becomes a plot "
        "with " + cin("source_aoi_id") + " recorded, so the origin stays visible.",
        "<b>GeoJSON import.</b> " + cin("import_plots_into_project") + " parses a FeatureCollection, "
        "validates each polygon, skips invalid features and reports them by index instead of failing "
        "the whole file.",
        "<b>Georeferenced slicing of an orthomosaic.</b> " + cin("analyse_plots_from_ortho") + " "
        "clips the raster per plot, runs the plugin on each slice and merges the slice metrics into "
        "one plot-level result with the pure " + cin("aggregate_slice_metrics") + ".",
    ])
    story += [P(
        "Measurement is geodesic over WGS 84, not planar. A polygon drawn in a projected view has its "
        "area computed on the ellipsoid, which is why a plot comparing two flights does not drift "
        "when the map is zoomed or re-projected.")]

    story += [H2("Indicators")]
    story += [P(
        "The " + cin("plot_indicator") + " table holds one row per plot, plugin and indicator name, "
        "with a numeric value or a text value, the unit, the execution that produced it and a "
        "timestamp. A plugin does not have to know about plots to make this work: the pipeline emits "
        "a metric per plot, the command stores it, and the table's uniqueness constraint makes "
        "“latest” a lookup. The text column exists so a class name (“moderate”) and a percentage can "
        "sit in one table without a type trick.")]

    story += [H2("The map layer follows the data")]
    story += [P(
        cin("publish_plots_layer") + " writes all plots of a project into one Map Explorer layer named "
        "<i>Plots — &lt;project&gt;</i>, with a popup carrying area, perimeter and the latest "
        "indicators. " + cin("sync_plots_layer") + " keeps it true: it republishes after an analysis, "
        "a rename, a delete or an import, and removes the layer once no plot is left. This is a small "
        "piece of engineering with a large usability effect — the map never shows a plot that no "
        "longer exists, and the analyst never has to press a refresh.")]

    story += [H2("Commands")]
    story += [mk.table([
        ["Group", "Commands"],
        ["CRUD", cin("create_plot") + ", " + cin("list_plots") + ", " + cin("get_plot_by_id") + ", " +
         cin("rename_plot") + ", " + cin("delete_plot")],
        ["Import", cin("import_plots_into_project")],
        ["Indicators", cin("save_plot_indicators") + ", " + cin("list_plot_indicators")],
        ["Map layer", cin("publish_plots_layer") + ", " + cin("sync_plots_layer")],
        ["Analysis", cin("analyse_plots_from_ortho")],
    ], [16, 84])]

    story += [H2("The interface")]
    story += [P(
        "Module 9 has no sidebar entry. Its surface is the <b>Plots</b> tab in the Map Explorer "
        "sidebar, implemented by " + cin("src/modules/module-09/PlotAnalyticsPanel.tsx") + " with the "
        "analysis dialog, the ranking card, the summary dialog and the rename dialog beside it. The "
        "former standalone page and its drawing map were removed rather than kept as a second way to "
        "do the same thing; a plot is drawn where the map already is.")]
    story += [P(
        "Statistics are computed in a pure helper (" + cin("plotAnalytics.ts") + ", tested by " +
        cin("plotAnalytics.test.ts") + "): count, mean, minimum, maximum and standard deviation per "
        "indicator, with ranking in either direction. Keeping that arithmetic outside the component "
        "is why the ranking card can be trusted without a screenshot.")]

    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented: create from AOI, import, rename, delete, orthomosaic analysis, statistics, "
        "ranking, per-plugin indicators, summaries and the map layer.",
        "Analysis from a single session image is disabled until the plugins clip to an AOI "
        "(issue ISU-9.4 in the module's requirements). The supported path is the orthomosaic.",
        "Plot geometry is validated as a polygon; multi-part and self-intersecting shapes are "
        "rejected rather than repaired.",
        "A plot is not a sampling design. Overlapping plots are allowed, and the module will happily "
        "report an indicator twice for the same ground.",
    ])
    return story


def chapter_module10():
    story = mk.chapter(
        "16", "Simple Temporal Change Analysis",
        "Two dates, one comparison: what changed in coverage and land cover, where the change sits, "
        "and a stored record that a report can cite.",
        "Module 10 · Simple temporal change analysis")

    story += [H2("What it does")]
    story += [P(
        "The module groups a session's images by acquisition date, compares two periods, and reports "
        "coverage change, land-cover change, tree-count change, a change magnitude and the regions "
        "where the change is significant. It does this without recomputing what plugins already "
        "measured: the coverage figures and masks published by Modules 4 to 8 and the indicators "
        "stored by Module 9 are read first, and the built-in ExG rule is a fallback rather than the "
        "default.")]
    story += [P(
        "That choice is the architectural point of the module. A temporal comparison is only as good "
        "as its two inputs, and re-deriving them would silently disagree with the numbers already "
        "shown in the dashboard.")]

    story += [H2("Structure")]
    story += mk.bullets([
        cin("modules/module_10/analysis/") + " — the pure functions behind the brief's items 10.1 to "
        "10.7: observation periods, before/after pairing, coverage change, land-cover and tree-count "
        "comparison, magnitude, significant areas.",
        cin("modules/module_10/coverage.rs") + " — ExG coverage from an image file, the fallback when "
        "no stored result exists.",
        cin("modules/module_10/spatial_change.rs") + " — mask difference, resampling to a common grid, "
        "connected change regions and their GeoJSON.",
        cin("modules/module_10/aggregator.rs") + " — adapters that pull stored Module 2, 5, 7, 8 and 9 "
        "metrics into the comparison's inputs.",
        cin("modules/module_10/comparisons.rs") + " — the " + cin("temporal_comparison") + " and " +
        cin("temporal_comparison_detail") + " tables.",
        cin("modules/module_10/visualization.rs") + " — summary lines and the payload the interface "
        "renders, including the wording of the temporal summary.",
    ])
    story += [P(
        "The page in the interface (" + cin("src/modules/module-10/") + ") selects two sessions or "
        "two periods, shows the comparison, and offers to publish the change regions as a Map "
        "Explorer layer. The layer is a Module 3 layer like any other, which means change can be "
        "inspected next to the imagery that produced it instead of in a separate view.")]

    story += [H2("Commands")]
    story += [mk.table([
        ["Command", "Purpose"],
        [cin("get_observation_periods"), "Group a session's images by acquisition date"],
        [cin("get_vegetation_change"), "Compare the two latest periods inside one session"],
        [cin("compare_sessions"), "Full cross-session comparison, persisted to history"],
        [cin("compare_project_timeline"), "Sequential comparison across all dated sessions"],
        [cin("get_land_cover_changes"), "Per-location land-cover comparison"],
        [cin("get_tree_count_changes"), "Per-location tree-count comparison"],
        [cin("get_change_magnitudes"), "Magnitude per location"],
        [cin("get_significant_change_areas"), "Thresholded areas per location"],
        [cin("detect_change_areas"), "Spatial gain/loss regions, published as a map layer"],
        [cin("get_change_summary"), "Stored comparisons for a project (dashboard input)"],
        [cin("export_comparison_json"), "Write a stored comparison to " +
         cin("map_storage/exports/")],
    ], [34, 66])]

    story += [H2("What a comparison stores")]
    story += [P(
        "A " + cin("temporal_comparison") + " row records the two sessions, the two periods, the "
        "parameters of the comparison and a summary payload; its detail rows hold the per-location "
        "figures. Storing the result rather than only showing it is what lets Module 11 present a "
        "temporal summary, and lets a report be regenerated a week later with the same numbers.")]
    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented end to end: stored outputs of Modules 1, 2, 5, 7, 8 and 9 in, comparison records "
        "and a map layer out.",
        "Two periods are required. A project with one observation date produces no comparison, and "
        "the dashboard shows an empty card rather than a zero.",
        "Registration between two flights is a resampling onto a common grid, not an orthorectified "
        "alignment. A comparison across very different flight lines carries a positional error that "
        "this module does not model.",
        "Change regions are connected components above a magnitude threshold; their boundaries are "
        "pixel edges, not surveyed lines.",
    ])
    return story


def chapter_module11():
    story = mk.chapter(
        "17", "Dashboard and Reporting",
        "Read-only presentation: one screen that summarises what the other modules stored, and four "
        "ways to take the numbers out of the application.",
        "Module 11 · Dashboard and reporting")

    story += [H2("What it does")]
    story += [P(
        "Module 11 recomputes nothing. It reads the project, its sessions and images, the plots and "
        "their indicators, the plugin results and the latest temporal comparison, and presents them as "
        "summary cards, per-session statistics, charts, a plot comparison, a searchable result "
        "explorer and an export preview. The discipline matters: a dashboard that recomputes will "
        "eventually disagree with the analysis it is meant to summarise.")]
    story += [P(
        "One counting rule is worth stating because it is easy to get wrong and the codebase enforces "
        "it: image runs and plot runs are counted apart. Per plugin there are " + cin("images") +
        " and " + cin("plots") + "; in total there are " + cin("imagePluginResults") + " and " +
        cin("plotPluginRuns") + ", with " + cin("pluginResults") + " as their sum. A plot run must "
        "never be added to an image count, because the two answer different questions.")]

    story += [H2("The screen")]
    story += mk.bullets([
        "Summary cards: projects, sessions, images, plots and total plot area.",
        "Per-session statistics: image counts, average sharpness, plotting coverage.",
        "Indicator and plugin charts, built from " + cin("plot_indicator") + " and " +
        cin("plugin_image_result") + " rather than from a second query path.",
        "A plot comparison card that ranks plots by a chosen indicator.",
        "An interactive result explorer: flattened plugin metrics per image, with a preview and a link "
        "into the map at that location.",
        "An export preview modal: the exact text of the artefact that will be written, with Save As "
        "and a quick download.",
    ])
    story += [P(
        "Every figure is empty rather than zero when the underlying module has no data. A project "
        "with one observation date has no temporal comparison; a project with no plots has no plot "
        "area. Showing a zero would be a fabricated measurement, and the interface avoids it.")]

    story += [H2("Exports and reports")]
    story += [mk.table([
        ["Output", "Command", "Contents"],
        ["Plot indicators, CSV", cin("export_dashboard_plot_csv"),
         "One row per plot and indicator, with units"],
        ["Plots, GeoJSON", cin("export_dashboard_plots_geojson"),
         "Plot boundaries with their latest indicators as properties"],
        ["Dashboard, JSON", cin("export_dashboard_json"),
         "Dashboard aggregates plus the explorer rows"],
        ["HTML report", cin("generate_dashboard_report"),
         "Self-contained printable report: summary, charts as tables, plot map, results"],
    ], [22, 34, 44])]
    story += [P(
        "Each command has a " + cin("preview_only") + " mode that returns the text instead of writing "
        "a file, which is what the modal shows. A real export is tracked as a " +
        cin("DashboardExport") + " background task, so a large project's report can be cancelled like "
        "any other job, and the file lands at the Save As path, else in the OS Downloads folder, else "
        "in " + cin("map_storage/exports/") + ".")]
    story += [P(
        "The HTML report is self-contained: one file, no external assets, printable. Its fixed "
        "wording comes from " + cin("modules/module_11/report_text.rs") + ", which holds parallel "
        "English and Indonesian tables, and the report takes " + cin("lang") + " from the interface so "
        "a user who works in Indonesian gets an Indonesian report. It is the only place where the "
        "Rust side produces prose, and both tables must be kept complete.")]

    story += [H2("The last commands in the tree")]
    story += [P(
        "The original Module 11 contract survives as " + cin("src-tauri/src/reporting.rs") + " and " +
        cin("reporting/commands.rs") + ", whose two commands (" + cin("generate_report") + " and " +
        cin("export_data") + ") delegate to the implementations above and reject XLSX. They are "
        "registered but no interface code calls them: the dashboard uses " +
        cin("commands/dashboard.rs") + " directly. They are kept for the same reason " +
        cin("map_controller.rs") + " is kept — an old contract that still compiles — and they are "
        "listed in " + cin("AGENTS.md") + " as a legacy exception rather than as an example to "
        "follow.")]

    story += [H2("Commands")]
    story += [mk.table([
        ["Command", "Purpose"],
        [cin("get_project_dashboard"), "Project summary, indicator aggregates, plugin usage, latest "
         "comparison"],
        [cin("list_dashboard_plugin_results"), "Flattened plugin metrics for the explorer"],
        [cin("export_dashboard_plot_csv"), "Plot indicators as CSV"],
        [cin("export_dashboard_plots_geojson"), "Plots as GeoJSON"],
        [cin("export_dashboard_json"), "Dashboard and explorer rows as JSON"],
        [cin("generate_dashboard_report"), "Printable HTML report in the UI language"],
        [cin("generate_report") + ", " + cin("export_data"), "Legacy contract, delegating to the "
         "above"],
    ], [34, 66])]

    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented: dashboard, explorer, chart suite, plot comparison, export preview and the HTML "
        "report, all following the global project switcher and the interface language.",
        "No PDF report. The printable artefact is HTML, which the browser can print; the platform does "
        "not embed a PDF engine.",
        "The report contains a plot map as an inline image, not an interactive map. A printed report "
        "cannot pan.",
        "Charts are summarised as tables inside the report, so the file stays self-contained and "
        "readable without JavaScript.",
    ])
    return story


def chapter_flow():
    story = mk.chapter(
        "18", "How the Numbers Travel",
        "One table per module and the path a measurement takes from a pixel to a number in a report.",
        "Cross-module data flow")

    story += [P(
        "The eleven modules are not a pipeline in the strict sense; they are a graph with one database "
        "at its centre. Table 18.1 is the map of that graph: for each module, the chapter that "
        "documents it, where its logic lives, what the user touches, and the table it owns or writes.")]
    story += [H2("System use cases"), P(
        "The diagram summarises the platform boundary and the principal analyst interactions. "
        "Plugin execution is delegated to isolated processes; persistent project and analysis records "
        "remain under the desktop application's storage boundary."), use_case_diagram()]
    story += [mk.table([
        ["Module", "Ch.", "Logic in", "Surface", "Owns or writes"],
        ["1 Image & project manager", "7", cin("module_01") + ", " + cin("commands/"),
         "Projects and sessions", cin("project, session, image, blur_queue")],
        ["2 Plugin system", "8", cin("plugin_manager/") + ", " + cin("commands/plugins"),
         "Plugin manager", cin("plugin_image_result, plugin_state.yaml")],
        ["3 Map explorer", "9", cin("module_03"), "The map itself", cin("aoi, annotation, layer, "
         "photo, sp_result")],
        ["4 Vegetation detection", "10", cin("plugins/rgb-vegetation-detection"), "Map and plot "
         "runs", "A published result row"],
        ["5 Coverage analytics", "11", cin("plugins/vegetation_coverage_analytics"), "Same", "Same"],
        ["6 Condition analysis", "12", cin("plugins/vegetation_condition_analysis"), "Same", "Same"],
        ["7 Tree detection", "13", cin("plugins/tree_detection"), "Same", "Same"],
        ["8 Land-cover classification", "14", cin("plugins/rgb-landcover-classification"), "Same",
         "Same"],
        ["9 Area & plot analytics", "15", cin("module_09") + ", " + cin("commands/plots"),
         "Plots tab", cin("plot, plot_indicator")],
        ["10 Temporal change", "16", cin("module_10") + ", " + cin("commands/temporal"),
         "Temporal page", cin("temporal_comparison")],
        ["11 Dashboard & reporting", "17", cin("module_11") + ", " + cin("commands/dashboard"),
         "Dashboard", "Reads everything; writes exports"],
    ], [24, 6, 28, 15, 27])]

    story += [H2("A measurement, end to end")]
    story += [P(
        "The following path is the one a coverage figure takes. Every step is a stored fact rather "
        "than an in-memory value, which is what makes the final number defensible.")]
    story += [data_flow_diagram()]
    story += mk.steps([
        "A JPEG is imported, copied into the library, hashed, integrity-checked and paired with its "
        "DNG. The row exists with GPS, time and dimensions (" + cin("image") + ").",
        "A user draws an area of interest on the map, or reuses an orthomosaic clip. The AOI is stored "
        "by Module 3 (" + cin("aoi") + ") and, for a plot, promoted into Module 9 (" + cin("plot") +
        ").",
        "The plugin runs with the image path, the resolved parameters and the AOI geometry. It writes "
        "a mask, an overlay and " + cin("result.yaml") + " into a run folder.",
        "The user publishes the run. Module 2 writes the metrics and artifact paths into " +
        cin("plugin_image_result") + ", keyed by image and plugin.",
        "For a plot analysis, Module 9 stores the per-plot metric into " + cin("plot_indicator") + " "
        "and republishes the plots layer so the map shows the new value.",
        "Module 10 reads the published metrics for two dates, compares them, and stores a " +
        cin("temporal_comparison") + " with its detail rows.",
        "Module 11 reads the comparison, the indicators and the results table, and presents them; an "
        "export or the HTML report captures them as they were at that moment.",
    ])
    story += [P(
        "Two properties follow from this and are worth verifying when the code changes. First, a "
        "number on the dashboard can always be traced back to a run folder that still exists, because "
        "the retention sweep protects referenced folders. Second, deleting a session or a plot "
        "removes the derived values with it or refuses — " + cin("delete_plot") + " and " +
        cin("delete_session") + " are the places to check when a stale figure appears.")]
    return story


def chapter_verification():
    story = mk.chapter(
        "19", "Verification, Reproach and Gaps",
        "What the test suite actually covers, how a claim in this document can be checked, and where "
        "the implementation is thinner than the brief.",
        "Quality")

    story += [H2("The test inventory")]
    story += [P(
        "At this commit the Rust tree contains 579 test functions, counted from " +
        cin("#[test]") + " attributes, and the interface has seven Vitest files beside the helpers "
        "they test. The distribution matters more than the number.")]
    story += [mk.table([
        ["Layer", "Covered by tests", "Not covered"],
        ["Pure module logic", "Import planning, JPEG/DNG pairing, metadata rules, blur z-score, "
         "geodesic geometry, plot statistics, temporal analysis, aggregation, plugin retention "
         "planning", "—"],
        ["Command implementations", cin("commands/e2e_tests.rs") + ": the " + cin("*_impl") +
         " functions run against a temporary SQLite file and library root, without a Tauri runtime",
         "Commands that need a real webview or a model"],
        ["Plugins", "Each crate's unit tests, contract checks and CLI tests; fixture imagery under " +
         cin("testdata/"), "Model accuracy (no labelled evaluation set in the tree)"],
        ["Interface", "Pure helpers: " + cin("plotAnalytics") + ", " + cin("sessionStats") + ", " +
         cin("importCompletion"), "Components, hooks and screens"],
        ["CI", "Lint, format, Clippy, " + cin("cargo test") + ", Vite build, Tauri build on Linux and "
         "Windows", "Plugin crates, Vitest, rustdoc"],
    ], [20, 48, 32])]
    story += [P(
        "The pattern the project asks new commands to follow is the third row: a heavy command exposes "
        "an " + cin("*_impl") + " function that takes " + cin("&AppState") + ", the " +
        cin("#[tauri::command]") + " wrapper stays thin, and the test drives the implementation. It "
        "is the only way to test file-touching code without launching a window, and it is written "
        "down in " + cin("AGENTS.md") + " for that reason.")]

    story += [H2("How to check a claim in this document")]
    story += mk.bullets([
        "A command name: search " + cin("#[tauri::command]") + " in the owning file, then confirm it "
        "is listed in " + cin("generate_handler!") + " in " + cin("lib.rs") + ". A function that "
        "exists but is not registered is not a command.",
        "A table or column: read the DDL constant in the module that owns it — " +
        cin("result_store.rs") + ", " + cin("plots.rs") + ", " + cin("indicators.rs") + ", " +
        cin("orm_schema.rs") + " — not this document.",
        "A module's current status: the " + cin("## Module N") + " section at the top of " +
        cin("lib.rs") + ", which is the project's own module index and is updated with the code.",
        "A plugin's parameters: its " + cin("plugin.yaml") + ", validated against " +
        cin("schemas/plugin.schema.yaml") + ".",
        "A path or an environment variable: " + cin("run()") + " in " + cin("lib.rs") + " and section "
        "4.1 of this document, in that order of authority.",
    ])
    story += [P(
        "The four pre-commit gates and CI are the mechanical part of verification: a change that does "
        "not pass them cannot be committed, and a change that passes them is at least formatted, "
        "lint-clean and type-correct. They say nothing about whether the analysis is right, which is "
        "why the test table above separates “the plan is correct” from “the model is accurate”.")]

    story += [H2("Gaps, stated plainly")]
    story += [P(
        "The brief asks for a project that is verifiable, functionally built and ready for open "
        "source. The first two are argued in chapters 3 and 19; the third has a list of things that a "
        "maintainer would want before publishing a release. They are listed here rather than hidden "
        "in an issue tracker.")]
    story += [mk.table([
        ["Gap", "Where", "Consequence"],
        ["Module 8 weights are untrained", cin("plugins/rgb-landcover-classification"),
         "The plugin validates and reports unhealthy; no land-cover analysis can be produced"],
        ["Plot analysis from one image is disabled", "Module 9 (ISU-9.4)",
         "The supported path is the orthomosaic; a single-photo plot is refused"],
        ["Plugin crates and Vitest are outside CI", ".github/workflows/ci.yml",
         "A broken plugin or a broken pure helper can be merged"],
        ["No plugin signature or version resolution", "Module 2 lifecycle",
         "Installation trusts the archive; fine locally, not fine for a public registry"],
        ["Legacy paths still compiled", cin("map_controller.rs") + ", " + cin("reporting.rs") + ", " +
         cin("plot_api.rs") + ", Module 3 " + cin("*_ipc_cmd.rs"),
         "Two ways to reach the same code; a newcomer can follow the wrong one"],
        ["No accuracy evaluation", "every model and index plugin",
         "The platform reports measurements, not validated accuracy figures"],
        ["Single-instance assumption", "startup lock and two connections",
         "Two instances cannot share the library safely; the second one skips reconciliation"],
    ], [28, 30, 42])]
    story += [P(
        "None of these is a defect in the sense of a failing test. Each is a boundary of what the "
        "project currently claims, and the document would be less useful if it omitted them.")]

    story += [H2("What “verifiable” means here")]
    story += [P(
        "A verifiable outcome in this project is one where a third party can re-run the analysis and "
        "obtain the same numbers. Four things make that possible: the input image is copied and "
        "hashed, so the analysed bytes are known; the parameters of a run are stored with its result; "
        "the result is a row in one database rather than a screenshot; and the export captures the "
        "aggregates with their provenance. A reader of a report produced by this platform can ask "
        "which image, which plugin, which parameters and which comparison, and receive a stored "
        "answer for each.")]
    story += [P(
        "The chain has a weak link that is stated rather than hidden: the link is only as strong as "
        "the plugin that produced it. The platform proves that a run happened, with which inputs and "
        "which parameters; it does not prove that the index threshold was the right one, or that the "
        "crown count is accurate. That second kind of proof needs a labelled sample, a stated "
        "precision and recall, and a note on the imagery the model was evaluated on. The project has "
        "the plumbing for it — a stored result per image, an export that carries the parameters, and "
        "a plugin contract that names its metrics — but not the evaluation itself, and chapter 19's "
        "table says so in the row that no reviewer would otherwise find.")]
    story += [P(
        "What remains, then, is a short and concrete list rather than a vague promise. Train the "
        "Module 8 weights and record the evaluation. Add a labelled sample for Module 7. Bring the "
        "plugin crates and the Vitest suite into CI. Migrate the two legacy shims and retire them. "
        "Each of those is a change in one place, with an existing test pattern to follow, which is the "
        "practical form of the word <i>maintainable</i> in a project of this size.")]
    return story


def appendices():
    story = []

    story += mk.chapter(
        "A", "Tauri Command Reference",
        "Every command function in the core, grouped by the file that declares it.",
        "Appendix")

    story += [P(
        "The registry in " + cin("lib.rs") + " holds 115 entries at this commit. The counts below are "
        "the " + cin("#[tauri::command]") + " functions declared per file; one of them (" +
        cin("commands/e2e_tests.rs") + ") exists only for tests. Module 3's 39 commands are declared "
        "inside " + cin("modules/module_03/") + " and listed in section 9.5.")]
    story += [mk.table([
        ["File", "Count", "Domain"],
        [cin("commands/session.rs"), "13", "Sessions, images within a session, deletion and moves"],
        [cin("commands/plugins.rs"), "14", "Plugin registry, lifecycle, jobs, results"],
        [cin("commands/temporal.rs"), "11", "Module 10 comparisons and change regions"],
        [cin("commands/plots.rs"), "11", "Module 9 plots, indicators, layer"],
        [cin("commands/project.rs"), "8", "Projects, duplicate matching, image statistics"],
        [cin("commands/dashboard.rs"), "6", "Module 11 dashboard, exports, report"],
        [cin("commands/background_tasks.rs"), "4", "Task listing, cancellation, retry, cleanup"],
        [cin("commands/image_preview.rs"), "3", "Preview, thumbnail, source thumbnail"],
        [cin("commands/import.rs"), "2", "Import and analysis-input resolution"],
        [cin("commands/aoi_analysis.rs"), "1", "Orthomosaic clip for an AOI"],
        [cin("commands/publish.rs"), "1", "Publish a plugin run"],
        [cin("commands/e2e_tests.rs"), "1", "Test-only harness"],
        [cin("lib.rs") + " (" + cin("greet") + ")", "1", "Template leftover"],
        [cin("module_03/*_ipc_cmd.rs"), "39", "Map Explorer (section 9.5)"],
    ], [38, 8, 54])]

    story += [H2("Commands by module, in one line each")]
    story += [P(
        "<b>Module 1</b>: import_images, get_analysis_input, get_duplicate_matches, preview_image, "
        "thumbnail_image, thumbnail_source_image, create_project, list_projects, get_project, "
        "update_project, delete_project, count_images_by_project, get_project_image_stats, "
        "create_session, get_session, get_sessions_by_project, update_session_name, "
        "update_session_status, delete_session, recalculate_session_date_range, get_images_by_session, "
        "get_image_metadata, assign_image_to_session, delete_image, move_image_to_session, "
        "copy_image_to_session, list_background_tasks, cancel_background_task, retry_blur_task, "
        "clear_finished_background_tasks.", "left")]
    story += [P(
        "<b>Module 2</b>: install_plugin, remove_plugin, set_plugin_status, update_plugin_config, "
        "get_installed_plugins, reload_plugins, get_plugin_details, query_compatible_plugins, "
        "check_plugin_health, start_plugin_job, abort_plugin_job, get_job_status, get_job_result, "
        "publish_plugin_run.", "left")]
    story += [P(
        "<b>Module 9</b>: create_plot, list_plots, get_plot_by_id, rename_plot, delete_plot, "
        "import_plots_into_project, save_plot_indicators, list_plot_indicators, publish_plots_layer, "
        "sync_plots_layer, analyse_plots_from_ortho.", "left")]
    story += [P(
        "<b>Module 10</b>: get_observation_periods, get_vegetation_change, compare_sessions, "
        "compare_project_timeline, get_land_cover_changes, get_tree_count_changes, "
        "get_change_magnitudes, get_significant_change_areas, detect_change_areas, "
        "get_change_summary, export_comparison_json.", "left")]
    story += [P(
        "<b>Module 11</b>: get_project_dashboard, list_dashboard_plugin_results, "
        "export_dashboard_plot_csv, export_dashboard_plots_geojson, export_dashboard_json, "
        "generate_dashboard_report, plus the legacy generate_report and export_data.", "left")]

    story += mk.chapter(
        "B", "Schema Reference",
        "The tables, their owner, and the columns a report or an integration depends on.",
        "Appendix")

    story += [mk.table([
        ["Table", "Primary key", "Notable columns"],
        [cin("project"), "id", "name, description, created_at, updated_at"],
        [cin("session"), "id", "project_id, name, date_start, date_end, status, created_at, "
         "updated_at"],
        [cin("image"), "id", "session_id, file_path, source_path, content_hash, location_lat, "
         "location_lon, gps_altitude_m, captured_at, width, height, format, make, camera_model, "
         "file_size, raw_sibling_id, analysis_ready, blur_score, is_blurry, heading_deg"],
        [cin("blur_queue"), "image id", "Queued JPEGs awaiting a score"],
        [cin("blur_finalize_queue"), "session id", "Sessions awaiting durable flag re-derivation"],
        [cin("plot"), "id", "project_id, session_id, name, geometry, source_aoi_id, area_m2, "
         "perimeter_m, created_at, updated_at"],
        [cin("plot_indicator"), "id", "plot_id, plugin_id, execution_id, indicator, unit, value, "
         "text_value, created_at; unique on (plot_id, plugin_id, indicator)"],
        [cin("plugin_image_result"), "id", "image_id, session_id, plugin_id, execution_id, metrics "
         "(JSON), artifacts (JSON), created_at; unique on (image_id, plugin_id)"],
        [cin("temporal_comparison"), "id", "project_id, the two sessions and periods, summary payload, "
         "created_at"],
        [cin("temporal_comparison_detail"), "id", "comparison_id, location, measured values"],
        [cin("aoi"), "id", "project_id, session_id, name, aoi_type, calculated_area_sq_m, perimeter_m, "
         "geometry, created_at, updated_at"],
        [cin("annotation"), "id", "project_id, session_id, image_id, schema_version, text, geometry, "
         "calculated_area_sq_m, calculated_length_m"],
        [cin("layer"), "id", "project_id, session_id, name, category, is_visible, opacity, z_index"],
        [cin("photo"), "id", "project_id, session_id, path, coordinates, captured_at"],
        [cin("sp_result"), "id", "project_id, session_id, name, kind, payload, created_at; " +
         cin("sp_result_feature") + " holds one row per feature"],
    ], [26, 12, 62])]
    story += [P(
        "SQLite types are deliberately loose: text identifiers (UUIDs), REAL for measurements, "
        "INTEGER for booleans and counts, TEXT for every timestamp (ISO 8601). JSON columns are TEXT "
        "and are written by Serde, so the schema never encodes a plugin's vocabulary.")]

    story += mk.chapter(
        "C", "Locations, Variables and Defaults",
        "The paths, the three environment variables, and the constants a maintainer will want to find.",
        "Appendix")

    story += [mk.table([
        ["Name", "Kind", "Value or meaning"],
        [cin("AAP_DB_PATH"), "environment", "Absolute path of the SQLite database; wins over "
         "everything"],
        [cin("AAP_LIBRARY_ROOT"), "environment", "Root of the imported-image library"],
        [cin("AAP_STORAGE_DIR"), "environment", "Root of Map Explorer storage (orthos, tiles, photos)"],
        [cin("<app-data>/aerial.db"), "file", "Default database"],
        [cin("<app-data>/library/"), "directory", "Imported copies and " + cin(".thumbs") + ", " +
         cin(".trash")],
        [cin("<app-data>/map_storage/"), "directory", "Map files, " + cin(".app.lock") + ", " +
         cin("exports/")],
        [cin("<app-data>/plugin_runs/"), "directory", "Run folders, named " + cin("exec_<date>_<id>")],
        [cin("plugins/plugin_state.yaml"), "file", "Enabled flags and parameter overrides"],
        [cin("schemas/plugin.schema.yaml"), "file", "Manifest contract"],
        [cin("schemas/execution_payload.schema.yaml"), "file", "What a plugin receives"],
        [cin("schemas/execution_result.schema.yaml"), "file", "What a plugin must return"],
        [cin("1420"), "port", "Vite dev server, fixed and strict; Tauri's devUrl expects it"],
        [cin("1280 px"), "constant", "Long edge below which blur scoring does not downscale further"],
        [cin("7 days"), "constant", "Age after which an unreferenced run folder is swept"],
        [cin("30 days"), "constant", "Age after which a trash batch is purged"],
        [cin("6"), "constant", "Maximum folder-import recursion depth"],
        [cin("60°"), "constant", "Assumed horizontal field of view when an image has no focal length"],
    ], [30, 14, 56])]

    story += mk.chapter(
        "D", "Glossary",
        "The project's own vocabulary, in the sense the code uses it.",
        "Appendix")
    story += [mk.table([
        ["Term", "Meaning in this project"],
        ["AOI", "Area of interest: a polygon drawn on the map, stored by Module 3, usable as an "
         "analysis region"],
        ["Analysis ready", "An image a plugin may analyse: a JPEG, or a DNG with a same-stem JPEG "
         "sibling"],
        ["Artifact", "A file a plugin wrote into its run folder: mask, overlay, GeoJSON, preview"],
        ["Bridge", "A Python child process a Rust plugin starts for model inference (Module 7)"],
        ["Coverage", "The share of an area classified as vegetation, and its area when a GSD is known"],
        ["Demo plugin", "A plugin tagged " + cin("demo") + "; discovered disabled because its output "
         "is fixed sample data"],
        ["Execution", "One plugin run on one input, identified by " + cin("execution_id")],
        ["GSD", "Ground sample distance: metres or centimetres of ground per pixel"],
        ["Indicator", "One named measurement a plugin reports for a plot, stored in " +
         cin("plot_indicator")],
        ["Job", "A supervised plugin process with a payload, an output directory and a timeout"],
        ["Manifest", cin("plugin.yaml") + ": the single file that declares a plugin's contract"],
        ["Plot", "A named, georeferenced polygon with geodesic area and perimeter, the unit of "
         "comparison"],
        ["Publish", "Promote a finished run's metrics and artifact paths into " +
         cin("plugin_image_result") + " so downstream modules can read them"],
        ["Run folder", "The directory holding one job's payload, result and artefacts"],
        ["Zonation", "A regular grid over a frame, each cell carrying its own class or measurement"],
    ], [18, 82])]
    return story
