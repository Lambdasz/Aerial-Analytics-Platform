"""Front matter and chapters 1-4: introduction, architecture and flow, data model, utilities."""

import manual_kit as mk
from common import H2, H3, P, cin, fn, formula, src
from diagrams_m6 import flow_diagram, layer_diagram


def front_matter():
    return mk.cover_and_front_matter(imprint=[
        "<b>Module 6 — RGB Vegetation Condition Analysis: Code Guidebook</b><br/>Edition 1.0, December 2026",
        "This edition describes the plugin crate in <i>plugins/vegetation_condition_analysis</i> as of "
        "commit <i>800708f</i> on the <i>main</i> branch, crate version 1.0.0. Signatures, constants and "
        "messages were copied from the source tree; where this guidebook and a later checkout disagree, "
        "the code has moved on.",
        "The worked example in chapters 1, 13 and 14 is a real run of both binaries of the plugin on one "
        "3976 × 2652 drone photograph from the project's test library. The coordinates given to that run "
        "are invented for the demonstration and do not locate the photograph.",
        "The literature behind the thresholds is cited as it is cited in the code: Coswosk et al. (2024), "
        "<i>Remote Sensing</i> 16(16) 3015; Peticilă et al. (2025), <i>AgriEngineering</i> 7(12) 431; "
        "Matyukira and Mhangara (2025), <i>Geocarto International</i> 40(1) 2509873.",
        "Licence: MIT. Copyright © 2026 Lambdaz. Typeset with ReportLab in the project's guidebook house "
        "style; the build script and its figures live in <i>docs/modules/module_6/source</i>.",
    ])


# ---------------------------------------------------------------------------------------
def chapter_intro():
    s = mk.chapter("1", "Introduction", "What Module 6 measures, how its code is organised, and how to read "
                   "the rest of this guidebook.", "Before you begin")
    s += [
        H2("What the module does"),
        P("Module 6 turns one ordinary RGB drone photograph into a quantitative statement about the "
          "<i>condition</i> of the vegetation in it. It first isolates the <i>canopy</i> (the pixels that are "
          "living vegetation), then measures how green that canopy is, describes its colour, sorts every "
          "canopy pixel into one of three condition classes, finds yellowing and browning leaves, and "
          "summarises the result per grid cell of the image and per field plot drawn by the user. "
          "It is shipped as a stand-alone Rust binary that the platform's plugin manager (Module 2) starts "
          "as a separate process, so a crash in the analysis can never take the desktop application down."),
        P("The project brief lists seven features for this module. The code implements each as a "
          "numbered submodule, M6.1 to M6.7, and keeps each in its own file:"),
        mk.table([
            ["Brief feature", "Submodule", "Main function", "File"],
            ["Green Intensity Analysis", "M6.1", cin("calculate_vari_grid"), src("domain/greenness.rs")],
            ["Vegetation Color Analysis", "M6.2", cin("analyze_color_characteristics"), src("domain/spectral.rs")],
            ["Vegetation Condition Classification", "M6.3", cin("classify_vegetation_condition"), src("domain/condition.rs")],
            ["Yellowing Detection", "M6.4", cin("detect_yellowing"), src("domain/yellowing.rs")],
            ["Browning Detection", "M6.5", cin("detect_browning"), src("domain/browning.rs")],
            ["Condition Zonation", "M6.6", cin("generate_zonation"), src("domain/zonation.rs")],
            ["Plot Condition Comparison", "M6.7", cin("evaluate_plot"), src("domain/zonation.rs")],
        ], [3.2, 1.3, 3.6, 3.2]),
        P("Two further files carry no submodule number but every run depends on them: "
          f"{src('domain/adapter.rs')} isolates the canopy (with Module 4's code or with its own colour "
          f"filter), and {src('domain/georef.rs')} works out where the image lies on the ground so that "
          f"areas of interest and plots can be cut out of it. {src('domain/pipeline.rs')} chains all of them."),
        mk.H2F("A result at a glance", mk.figure(
            "panel.jpg",
            "The comparison panel written by the experiment binary for the sample photograph.",
            marks=[(60, 140), (800, 140), (1540, 140), (60, 700), (800, 700), (1540, 700)],
            legend=[
                "<b>Original photograph.</b> The RGB pixels as loaded, scaled to 0–1.",
                "<b>Canopy mask.</b> Canopy pixels tinted green, the rest greyed; 48.96 % of this image.",
                "<b>VARI map (M6.1).</b> Greenness of each canopy pixel on a red–yellow–green scale from –0.1 to 0.45.",
                "<b>Condition classes (M6.3).</b> Vigorous, moderate stress and severe stress, with their shares.",
                "<b>Yellowing (M6.4).</b> Chlorotic canopy pixels tinted yellow; 5.08 % of the canopy.",
                "<b>Browning (M6.5).</b> Necrotic canopy pixels tinted orange; 12.71 % of the canopy.",
            ])),
        H2("How this guidebook is organised"),
        P("The chapters follow the code from the bottom up, so that every function is explained after "
          "the types and helpers it uses, and end with the run as a whole."),
        mk.table([
            ["Chapter", "Covers", "Source"],
            ["2  Architecture and Flow", "Layers, design rules, one run end to end", "the whole crate"],
            ["3  The Data Model", "Constants, types, accumulators, errors", src("models/")],
            ["4  Utilities", "Rounding, colour space, pixel indices, parameter parsing", src("utils/")],
            ["5  Isolating the Canopy", "Module 4 bridge, colour filter, mask file, AOI cut", src("domain/adapter.rs")],
            ["6  Greenness and Colour", "M6.1 and M6.2", "greenness.rs, spectral.rs"],
            ["7  Classifying Condition", "M6.3", "condition.rs"],
            ["8  Yellowing and Browning", "M6.4 and M6.5", "yellowing.rs, browning.rs"],
            ["9  Placing the Image on the Map", "Bounds, GSD, point-in-polygon", "georef.rs"],
            ["10  Zones and Plots", "M6.6 and M6.7", "zonation.rs"],
            ["11  The Analysis Pipeline", "How the submodules are chained", "pipeline.rs"],
            ["12  Views", "result.yaml, GeoJSON, PNG layers, panel", src("views/")],
            ["13  Controllers and Binaries", "Command line, plugin contract, disk I/O", src("controllers/") + ", " + src("bin/")],
            ["14  Testing and Verification", "Test suites and the worked example", cin("tests/")],
            ["A, B", "Function index; parameters and metrics", "—"],
        ], [3.6, 4.4, 3.4]),
        H2("Conventions"),
    ]
    s += mk.bullets([
        f"Rust identifiers, file names and commands are set in monospace: {cin('analyze_vegetation_scene')}, "
        f"{src('domain/pipeline.rs')}, {cin('cargo test')}. Paths are relative to the plugin folder "
        f"{cin('plugins/vegetation_condition_analysis')} unless they start with the repository root.",
        "Each function entry opens with its name, then its signature exactly as in the source (doc comments "
        "and bodies left out), then what it does, how, and when it fails.",
        "Formulas are written in italic with R, G and B as the red, green and blue channel scaled to 0–1 "
        "and ε (epsilon) as the guard constant 10<super>–6</super> of section 3.1.",
        "Numbered markers on a figure match the numbered list beneath it.",
        "A <i>Note</i> gives background, a <i>Tip</i> a better way, and <i>Important</i> marks a behaviour "
        "that can give a surprising result.",
        "The doc comments in the source are written in Indonesian; this guidebook explains them in English "
        "and does not quote them.",
    ])
    s.append(mk.note("note", "Every public function in the crate carries a runnable example in its doc "
                     "comment. Those examples are compiled and run by <i>cargo test</i> as doctests (68 of them, "
                     "see chapter 14), so the small inputs and outputs quoted in this guidebook are checked "
                     "on every test run."))
    return s


# ---------------------------------------------------------------------------------------
def chapter_architecture():
    s = mk.chapter("2", "Architecture and Flow", "How the crate is layered, which rules the code follows, and "
                   "what happens, call by call, when the plugin runs.", "Module 6 · Overview")
    s += [
        H2("The crate"),
        P(f"The package {cin('vegetation-condition-analysis')} (edition 2021) builds a library named "
          f"{cin('vegetation_condition')} and two binaries on top of it: {cin('main')}, the plugin "
          f"entry point named in {cin('plugin.yaml')} as {cin('bin/main')}, and {cin('experiment')}, a "
          "batch runner for research that processes a whole folder of photographs. Both binaries hold "
          "almost no logic; they call the library."),
        mk.table([
            ["Dependency", "Used for"],
            [cin("rgb-vegetation-detection") + " (path ../rgb-vegetation-detection)", "Module 4: image loading with the JPEG integrity check, ExG/ExR/VARI index masks, green statistics, GSD and WGS84 bounds"],
            [cin("image"), "Reading mask PNGs, writing RGBA layers and the RGB panel"],
            [cin("serde_json"), "The in-memory form of every payload, parameter set and result"],
            [cin("serde_yaml"), "Reading payload.yaml and plugin.yaml, writing result.yaml"],
            [cin("thiserror"), "The PluginError enum"],
        ], [4.2, 6.8]),
        mk.H2F("Layers", layer_diagram()),
        P("The library is split into five modules, declared in " + src("lib.rs") + ", in the shape the "
          "code itself calls <i>Functional Core / Imperative Shell</i>. Everything that touches the disk or "
          "stdout sits in " + src("controllers/") + " and the two binaries. Everything else is pure: given the "
          "same arguments a function returns the same value and changes nothing outside itself, which is "
          "what lets every one of them carry a doctest."),
        mk.table([
            ["Module", "Role", "Pure?"],
            [src("models/"), "Data only: constants, value types, fold accumulators, errors", "yes"],
            [src("utils/"), "Small helpers shared by every layer: rounding, colour, grid iteration, parameter parsing", "yes"],
            [src("domain/"), "The analysis: canopy isolation, M6.1 to M6.7, georeferencing, the pipeline", "yes"],
            [src("views/"), "Turning results into result.yaml values, GeoJSON, RGBA buffers, CSV text, the panel", "yes"],
            [src("controllers/"), "Command line parsing, the Module 2 contract, every file read and write", "no"],
        ], [2.6, 7.4, 1.0]),
        H2("Design rules found in the code"),
        P("A handful of rules hold across the whole crate. Knowing them makes the individual functions "
          "easier to read."),
    ]
    s += mk.bullets([
        "<b>No mutation.</b> Apart from the JPEG checker shared with the other RGB plugins (<i>contract_check.rs</i>), the crate contains no <i>let mut</i>. Totals are computed with "
        "<i>fold</i> over immutable accumulators (section 3.5) that return a new value at every step.",
        "<b>At most two arguments.</b> Every binary and the library start with "
        "<i>#![deny(clippy::too_many_arguments)]</i>, and the crate's <i>clippy.toml</i> lowers the limit "
        "to two. Functions that need more take a tuple (<i>image_dims: (usize, usize)</i>) or a small "
        "borrowing struct such as <i>CanopyView</i> or <i>AnalysisInput</i>.",
        "<b>Currying for per-pixel rules.</b> Classifiers are built once from their thresholds and "
        "returned as closures: <i>make_condition_classifier</i>, <i>make_yellowing_predicate</i>, "
        "<i>make_browning_predicate</i>. The closure is then mapped over the pixels.",
        "<b>Masks are data, not flags.</b> A <i>BinaryMask</i> holds one byte (0 or 1) per pixel in "
        "row-major order; every grid in the crate (VARI values, class codes, AOI selectors) uses the same "
        "order, so they are combined with <i>zip</i>.",
        "<b>Errors are values.</b> Fallible functions return <i>Result&lt;T&gt;</i> and are chained with "
        "<i>and_then</i> and <i>map_err</i>; the shell turns the first error into a failure result.",
        "<b>Missing documentation does not compile.</b> <i>#![deny(missing_docs)]</i> makes every public "
        "item carry a doc comment.",
    ])
    s += [
        mk.H2F("One run, end to end", flow_diagram()),
        P(f"The plugin manager writes a {cin('payload.yaml')} into the run folder and starts "
          f"{cin('bin/main --input payload.yaml --output result.yaml')}. The call chain is:"),
    ]
    s += mk.steps([
        f"{cin('main')} collects the arguments and asks {cin('parse_main_cli')} which action they name "
        "(section 13.1). For <i>Execute</i> it calls " + cin("run_analysis") + " and uses its return value "
        "as the process exit code.",
        f"{cin('run_analysis')} starts a timer, reads the payload with {cin('read_yaml_payload')} and "
        f"hands it to {cin('execute_payload')}. Whatever goes wrong below this point arrives back here as "
        "one error message.",
        f"{cin('execute_payload')} checks the parameters against the embedded manifest "
        f"({cin('validate_parameters')}), then prints <i>PROGRESS</i> at 10 % and loads the image through "
        "Module 4.",
        "At 25 % it builds the canopy mask from the chosen source, parses the pipeline thresholds, "
        "resolves the image's geographic bounds, the AOI ring and the plot polygons.",
        f"At 55 % it calls the pure pipeline {cin('analyze_vegetation_scene')} (chapter 11), then merges "
        "a plot parsing warning, if any, into the result's warnings.",
        f"At 85 % {cin('write_plugin_artifacts')} saves the PNG layers and, when the image is "
        "georeferenced, the zonation and plot GeoJSON files.",
        f"At 100 % the result value is assembled by {cin('build_execution_result_value')} and written "
        "as result.yaml. The process exits with 0; any error instead writes a <i>failure</i> result "
        "and exits with 1.",
    ])
    s.append(mk.note("tip", "To follow a run in the source, open " + src("controllers/plugin_controller.rs") +
                     " at <i>execute_payload</i>: its 70 lines name every function of the run in order, and "
                     "each name leads to one section of this guidebook (Appendix A)."))
    return s


# ---------------------------------------------------------------------------------------
def chapter_models():
    s = mk.chapter("3", "The Data Model", "The constants, value types, fold accumulators and errors that "
                   "every other layer of the crate is written in terms of.", "Module 6 · models/")
    s += [
        H2("Constants and their sources"),
        P(f"{src('models/constants.rs')} holds every default threshold, so that the parameter parser, the "
          "doctests and the manifest defaults can all refer to the same number. The literature behind "
          "each group is cited in the file."),
        mk.table([
            ["Constant", "Value", "Meaning"],
            [cin("EPSILON"), "1e-6", "Added to denominators so no division is by zero"],
            [cin("RGB_BYTE_SCALE"), "255.0", "Divisor from 8-bit channels to 0–1"],
            [cin("METERS_PER_DEGREE_LAT"), "111 320", "Metres per degree of latitude"],
            [cin("ASSUMED_HFOV_DEG"), "60.0", "Horizontal field of view when EXIF has no focal length"],
            [cin("DEFAULT_EXG_THRESHOLD"), "0.04", "Canopy: chromatic ExG must exceed this"],
            [cin("DEFAULT_MIN_BRIGHTNESS") + ", " + cin("DEFAULT_MAX_BRIGHTNESS"), "0.08, 0.95", "Canopy: brightness window that drops shadow and glare (Peticilă et al. 2025)"],
            [cin("DEFAULT_MODULE4_METHOD") + ", " + cin("DEFAULT_MODULE4_THRESHOLD"), "\"ExG\", 0.10", "Canopy from Module 4's index mask"],
            [cin("DEFAULT_VARI_VIGOROUS"), "0.25", "VARI at or above: vigorous (Coswosk et al. 2024)"],
            [cin("DEFAULT_VARI_MODERATE"), "0.05", "VARI at or above, below vigorous: moderate stress"],
            [cin("DEFAULT_YELLOWING_HUE_MIN") + ", " + cin("…HUE_MAX"), "50, 75 degrees", "Hue window of chlorosis"],
            [cin("DEFAULT_YELLOWING_SAT_MIN"), "0.20", "Saturation a yellow pixel must exceed"],
            [cin("DEFAULT_BROWNING_MIN_RBVI"), "0.15", "RBVI a necrotic pixel must exceed (Matyukira and Mhangara 2025)"],
            [cin("DEFAULT_BROWNING_R_G_RATIO"), "0.90", "Red must exceed 0.9 × green"],
            [cin("DEFAULT_GRID_SIZE") + ", " + cin("MAX_GRID_SIZE"), "4, 64", "Zonation cells per side and the hard upper limit"],
            [cin("YELLOWING_TINT_RGB"), "[240, 200, 40]", "Colour of the yellowing PNG layer"],
            [cin("BROWNING_TINT_RGB"), "[178, 84, 34]", "Colour of the browning PNG layer"],
        ], [4.4, 2.0, 5.0]),
        H2("Images, masks and classes"),
        P(f"{src('models/domain.rs')} defines the value types the analysis passes around. All derive "
          f"{cin('Debug')} and {cin('Clone')}; the small ones are also {cin('Copy')}."),
        mk.table([
            ["Type", "Fields", "Notes"],
            [cin("NormalizedRgb"), cin("width, height, pixels: Vec<[f64; 3]>"), "Channels in 0–1, row-major"],
            [cin("HslPixel"), cin("hue_deg, saturation, lightness"), "Hue in [0, 360), the others in 0–1"],
            [cin("BinaryMask"), cin("width, height, data: Vec<u8>"), cin("count_active()") + " counts non-zero bytes"],
            [cin("ConditionClass"), "NonVegetation = 0, SevereStress = 1, ModerateStress = 2, Vigorous = 3",
             cin("code()") + ", " + cin("as_str()") + " (\"none\", \"severe_stress\", \"moderate_stress\", \"vigorous\"), " + cin("from_code()")],
            [cin("Module4Metrics"), cin("green_coverage_px, mean_green, std_green, max_green"), "Statistics reported by Module 4"],
            [cin("ArtifactRecord"), cin("key, file_path, format, bounds"), "One written file, for result.yaml"],
        ], [2.6, 4.6, 4.2]),
        H2("Configuration types"),
        P("Every threshold is grouped into a small Copy struct with a " + cin("canonical()") + " constructor "
          "that returns the defaults of section 3.1. " + cin("PipelineConfig") + " gathers them for the "
          "pipeline; " + cin("CanopyMaskSource") + " says where the canopy comes from."),
        mk.table([
            ["Type", "Fields or variants"],
            [cin("CanopyFilterConfig"), cin("exg_threshold, min_brightness, max_brightness")],
            [cin("CanopyMaskSource"), cin("Module4Index { method, threshold }") + " · " + cin("AutoChromatic(CanopyFilterConfig)") + " · " + cin("MaskFile(PathBuf)") + "; " + cin("module4_default()") + " gives ExG at 0.10"],
            [cin("ConditionThresholds"), cin("vigorous, moderate")],
            [cin("YellowingFilter"), cin("hue_min, hue_max, sat_min")],
            [cin("BrowningFilter"), cin("min_rbvi, r_g_ratio")],
            [cin("PipelineConfig"), cin("thresholds, yellowing, browning, grid_size")],
        ], [3.0, 8.4]),
        H2("Borrowing contexts"),
        P("To keep to two arguments without copying large buffers, the pipeline bundles references into "
          "short-lived structs. They own nothing; their lifetime parameter ties them to the data they "
          "point at."),
        mk.table([
            ["Struct", "Borrows", "Used by"],
            [cin("CanopyView<'a>"), cin("rgb: &NormalizedRgb, canopy: &BinaryMask"), "M6.1 method dispatch, M6.4, M6.5"],
            [cin("CanopyContext<'a>"), cin("canopy, vari_grid: &[f64], classes: &[u8]"), "M6.6 zonation, M6.7 plots"],
            [cin("AnalysisInput<'a>"), cin("image_name, raw_rgb, canopy, config, bounds, aoi_ring, plot_requests"), "The pipeline entry"],
            [cin("PlotQuery<'a>"), cin("plot_id: &str, keep: &[bool]"), "One plot evaluation"],
        ], [2.8, 5.0, 3.6]),
        P(cin("ColorStats") + " (means and population standard deviations of R, G and B, mean hue, mean "
          "saturation; " + cin("zeros()") + "), " + cin("ConditionStats") + " (pixel counts and percentages per "
          "class; " + cin("empty()") + ") and the large " + cin("VegetationAnalysisOutput") + " are the results. "
          "The last one holds, for one image, every intermediate grid as well as the totals: the normalised "
          "pixels, the effective canopy, the VARI grid, the class codes, both symptom masks, the zonation "
          "cells, the plot results with their rings, the best and worst plot, and the warnings. The views "
          "read everything they draw from it."),
        H2("Fold accumulators"),
        P(f"{src('models/accumulators.rs')} replaces every counting loop. Each accumulator is a Copy struct with "
          "a " + cin("ZERO") + " constant and a method " + cin("next(self, item) -> Self") + " that returns the "
          "next state, so a sum over pixels reads " + cin("iter.fold(Acc::ZERO, Acc::next)") + "."),
        mk.table([
            ["Accumulator", "Item", "What next adds"],
            [cin("VariAccumulator { sum, count }"), cin("(vari, mask)"), "VARI and 1, only when mask is not 0"],
            [cin("SpectralMeanAccumulator"), cin("([r, g, b], HslPixel)"), "count, the three channels, hue and saturation"],
            [cin("SpectralVarianceAccumulator"), cin("(pixel, mean)"), "squared distances from the mean per channel"],
            [cin("ConditionAccumulator"), cin("(mask, class_code)"), "canopy count; vigorous for code 3, moderate for 2, severe for any other code"],
            [cin("PlotAccumulator"), cin("(selected, (mask, class, vari))"), "pixels inside the plot, and a VariAccumulator and ConditionAccumulator over them"],
        ], [3.8, 3.2, 4.4]),
        H2("Places and plots"),
        P(f"{src('models/spatial.rs')} carries the geography: " + cin("GeoPoint { lon, lat }") + "; "
          + cin("GeoBounds([min_lon, min_lat, max_lon, max_lat])") + " with " + cin("as_array()") + "; "
          + cin("RasterExtent { bounds, width, height }") + ", which ties bounds to a pixel grid; "
          + cin("GridSpec") + " and " + cin("GridCoord") + " for zonation; " + cin("GridCell") + " with its pixel "
          "rectangle and class counts; " + cin("PlotRequest { plot_id, ring }") + " as parsed from the "
          "parameters; " + cin("PlotRingEntry") + ", a (plot id, ring) pair kept for the GeoJSON output; and "
          + cin("PlotResult") + " with mean VARI, class shares and the dominant condition of one plot."),
        H2("Errors"),
        P(f"{src('models/error.rs')} defines " + cin("PluginError") + " with three variants, each holding a message: "
          + cin("Io") + " (“IO error: …”), " + cin("Value") + " (“Invalid value: …”) and "
          + cin("FileNotFound") + " (“File not found: …”). " + cin("AnalysisError") + " is an alias of it "
          "and " + cin("Result<T>") + " is " + cin("std::result::Result<T, PluginError>") + "."),
    ]
    s += fn("PluginError::from_module4", "pub fn from_module4(err: rgb_vegetation::AnalysisError) -> Self",
            "Translates an error raised inside Module 4 into this crate's type, so that "
            + cin(".map_err(PluginError::from_module4)") + " can follow any Module 4 call. FileNotFound and Io "
            "keep their variant; Module 4's UnsupportedFormat and Value both become " + cin("Value") + ".")
    return s


# ---------------------------------------------------------------------------------------
def chapter_utils():
    s = mk.chapter("4", "Utilities", "The small pure helpers for numbers, colour, pixel indices, grids and "
                   "parameters that every analysis function builds on.", "Module 6 · utils/")
    s += [H2("Numbers: math.rs")]
    s += fn("round_decimals", "pub fn round_decimals(value: f64, decimals: i32) -> f64",
            "Rounds to the given number of decimal places by multiplying by 10<super>decimals</super>, "
            "rounding half away from zero and dividing back. NaN and infinities are returned unchanged, so a "
            "bad value stays visible instead of turning into a number. " + cin("round_decimals(12.3456, 2)") + " is 12.35.")
    s += fn("round6", "pub fn round6(value: f64) -> f64",
            "Rounds to six places, the precision of every metric in result.yaml and the GeoJSON files.")
    s += fn("safe_percentage", "pub fn safe_percentage(numerator: usize, denominator: usize) -> f64",
            "Returns numerator ÷ denominator × 100, or 0.0 when the denominator is zero. Every share in the "
            "crate (coverage, class shares, symptom shares) goes through it, which is why an image with no "
            "canopy reports 0 % rather than failing.")
    s += fn("safe_pct_round6", "pub fn safe_pct_round6(numerator: usize, denominator: usize) -> f64",
            "safe_percentage followed by round6; " + cin("safe_pct_round6(1, 3)") + " is 33.333333.")
    s += fn("canopy_hit_percentage", "pub fn canopy_hit_percentage(hits: &BinaryMask, canopy: &BinaryMask) -> f64",
            "The share of canopy pixels that a symptom mask marks: active pixels of <i>hits</i> over active "
            "pixels of <i>canopy</i>. M6.4 and M6.5 report their results with it. The symptom masks are "
            "built only inside the canopy, so the result is always between 0 and 100.")
    s += fn("sortable_f64_key", "pub fn sortable_f64_key(value: f64) -> u64",
            "Maps a float to an integer whose order is the IEEE-754 total order of the floats: for a negative "
            "number all bits are flipped, for a positive one only the sign bit. The result can be a "
            "BTreeMap key, which is how plots are ranked without sorting a vector in place (section 10.2). "
            "Negative numbers order before 0.0, and 0.0 before 0.25.")
    s += [H2("Colour and pixel indices: color.rs"),
          P("All formulas take one pixel " + cin("&[f64; 3]") + " with channels in 0–1 and are guarded with ε.")]
    s += fn("rgb_to_hsl", "pub fn rgb_to_hsl(pixel: &[f64; 3]) -> HslPixel",
            "The standard RGB to HSL conversion. With C<sub>max</sub> and C<sub>min</sub> the largest and "
            "smallest channel and Δ their difference, lightness is (C<sub>max</sub> + C<sub>min</sub>) / 2. "
            "Saturation is Δ divided by (C<sub>max</sub> + C<sub>min</sub>) when lightness &lt;= 0.5 and by "
            "(2 – C<sub>max</sub> – C<sub>min</sub>) otherwise, both plus ε, clamped to 0–1; a grey pixel "
            "(Δ &lt; ε) has saturation 0.",
            "Hue depends on which channel is largest: 60 × ((G – B)/Δ mod 6) for red, 60 × ((B – R)/Δ + 2) "
            "for green, 60 × ((R – G)/Δ + 4) for blue, then wrapped into [0, 360) with "
            + cin("rem_euclid") + ". Pure yellow [1, 1, 0] gives hue 60° and saturation 1.")
    s += fn("hsl_to_rgb", "pub fn hsl_to_rgb(hsl: &HslPixel) -> [f64; 3]",
            "The inverse, by chroma C = (1 – |2L – 1|) × S, the hue sector H/60 and the secondary component "
            "X = C × (1 – |(sector mod 2) – 1|). No step of a run calls it; it is public so that tests can check that a round trip returns "
            "the original pixel within 10<super>–5</super>.")
    s += fn("pixel_vari", "pub fn pixel_vari(pixel: &[f64; 3]) -> f64",
            "The <i>Visible Atmospherically Resistant Index</i>, the greenness measure of M6.1:",
            extra=[formula("VARI = (G – R) / (G + R – B), clamped to [–1, 1]"),
                   P("When the denominator is within ε of zero it is replaced by ε, and the clamp keeps the "
                     "result in range for the dark or blue pixels where the denominator becomes small. "
                     "[0.2, 0.6, 0.1] gives 0.4 / 0.7, about 0.571.")])
    s += fn("pixel_rbvi", "pub fn pixel_rbvi(pixel: &[f64; 3]) -> f64",
            "The <i>Red–Blue Vegetation Index</i> used by M6.5 to find dry, brown tissue:",
            extra=[formula("RBVI = (R – B) / (R + B + ε)"),
                   P("[0.6, 0.4, 0.2] gives 0.5: a brown pixel has much more red than blue.")])
    s += fn("pixel_chromatic_exg", "pub fn pixel_chromatic_exg(pixel: &[f64; 3]) -> f64",
            "<i>Excess Green</i> on chromatic (brightness-independent) coordinates, the canopy test of the "
            "automatic filter:",
            extra=[formula("ExG = (2G – R – B) / (R + G + B + ε)")])
    s += fn("pixel_brightness", "pub fn pixel_brightness(pixel: &[f64; 3]) -> f64",
            "The plain mean of the three channels, (R + G + B + ε) / 3, used for the brightness window of the "
            "canopy filter.")
    s += [H2("Grids: grid.rs")]
    s += fn("cartesian", ["pub fn cartesian<T: Copy>(rows: Range<T>, cols: Range<T>) -> impl Iterator<Item = (T, T)>",
                          "where Range<T>: Iterator<Item = T> + Clone"],
            "Yields every (row, col) pair, row by row. It replaces the nested loop that georeferencing, "
            "zonation and the panel renderer would otherwise each write: " + cin("cartesian(0..2, 0..3)") +
            " yields (0,0), (0,1), (0,2), (1,0), (1,1), (1,2). An empty range yields nothing.")
    s += [H2("Parameters: params.rs"),
          P("The parameters arrive as a " + cin("serde_json::Value") + " built from YAML. These parsers turn them "
            "into the typed configuration of chapter 3. They run after the contract check of section 13.2, "
            "so they mostly deal with defaults and with the relations between two values that a per-field "
            "check cannot see.")]
    s += fn("number_param", "pub fn number_param(parameters: &Value, key_and_fallback: (&str, f64)) -> f64",
            "Reads one number. A JSON number or a numeric string (\"8\", trimmed) is accepted if finite; "
            "anything else, including a missing key, returns the fallback. The key and fallback come as one "
            "tuple to keep to two arguments.")
    s += fn("extract_lon_lat_ring (private)", "fn extract_lon_lat_ring(coords: &[Value]) -> Option<Vec<(f64, f64)>>",
            "Turns a GeoJSON coordinate array into (lon, lat) pairs, skipping entries that are not two numbers, "
            "and returns None when fewer than three pairs remain. Shared by aoi_ring and parse_plot_requests.")
    s += fn("parse_pipeline_config", "pub fn parse_pipeline_config(parameters: &Value) -> Result<PipelineConfig>",
            "Builds the thresholds, yellowing and browning filters and the grid size, each from its parameter "
            "or its default. It rejects two inverted ranges with " + cin("PluginError::Value") + ": "
            "threshold_moderate above threshold_vigorous, and yellowing_hue_min above yellowing_hue_max. "
            "Without these checks an inverted range would quietly classify nothing. The grid size is "
            "raised to at least 1 and truncated to an integer.")
    s += fn("parse_canopy_source", "pub fn parse_canopy_source(parameters: &Value) -> Result<CanopyMaskSource>",
            "Reads <i>mask_source</i> (default \"auto\"). \"auto\" builds a CanopyFilterConfig and rejects a "
            "min_brightness that is not below max_brightness; \"module4\" takes module4_method (default "
            "ExG) and module4_threshold (default 0.10); \"file\" requires a non-empty mask_path. Any other "
            "value fails with “mask_source must be 'auto', 'module4', or 'file', got …”.")
    s += fn("parse_bounds_override", "pub fn parse_bounds_override(parameters: &Value) -> Option<GeoBounds>",
            "Reads <i>image_bounds</i>, given either as an array or as a JSON string such as "
            "\"[115.0, 29.0, 116.0, 30.0]\". Only four finite numbers with max_lon &gt; min_lon and "
            "max_lat &gt; min_lat are accepted; anything else is None, so georeferencing falls back to "
            "the next source (section 9.1). Modules 3 and 9 inject this key when they run the plugin "
            "on a map image.")
    s += fn("aoi_ring", "pub fn aoi_ring(payload: &Value) -> Option<Vec<(f64, f64)>>",
            "Takes the outer ring of " + cin("payload.aoi.geometry.coordinates") + " (the first ring of a "
            "GeoJSON polygon) as (lon, lat) pairs, if it has at least three valid points. Note that it "
            "reads the whole payload, not the parameters: the AOI is part of the execution request.")
    s += fn("parse_plot_requests", "pub fn parse_plot_requests(parameters: &Value) -> std::result::Result<Vec<PlotRequest>, String>",
            "Reads <i>plots</i>, an array or a JSON string of objects with <i>plot_id</i> and <i>polygon</i>. "
            "A missing id becomes plot_1, plot_2 … by position. A polygon that is missing or has fewer than "
            "three pairs fails the whole list with a message naming the plot. An empty or absent value "
            "gives an empty list.",
            "Unlike the other parsers this one returns a plain String error. The controller does not stop "
            "on it: the message becomes a warning in result.yaml and the run continues without plots.")
    return s
