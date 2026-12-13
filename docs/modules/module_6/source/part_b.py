"""Chapters 5-11: canopy isolation, M6.1-M6.7, georeferencing and the pipeline."""

import manual_kit as mk
from common import H2, H3, P, cin, fn, formula, src
from diagrams_m6 import pipeline_diagram

PANEL_ROW1, PANEL_ROW2 = (120, 650), (676, 1205)


def _panel(col, row, caption, width=0.62):
    x0 = (30, 770, 1510)[col]
    x1 = (750, 1490, 2350)[col]
    y0, y1 = (PANEL_ROW1, PANEL_ROW2)[row]
    return mk.figure("panel.jpg", caption, crop=(x0, y0, x1, y1), width=width)


# ---------------------------------------------------------------------------------------
def chapter_canopy():
    s = mk.chapter("5", "Isolating the Canopy", "How the plugin decides which pixels are living vegetation "
                   "before any condition is measured, and how it uses Module 4 to do so.", "Module 6 · domain/adapter.rs")
    s += [
        H2("Why the canopy comes first"),
        P("Every condition measure of Module 6 is a statement about vegetation. Measured over the whole "
          "photograph, the mean VARI of a field would fall every time a road or a roof came into view. So "
          "each submodule takes a canopy mask and ignores the pixels outside it, and each percentage it "
          "reports is a share <i>of the canopy</i>. The canopy can come from three sources, chosen with "
          "the <i>mask_source</i> parameter and parsed by " + cin("parse_canopy_source") + " (section 4.4)."),
        mk.table([
            ["mask_source", "Variant", "How the mask is made"],
            ["auto (default)", cin("AutoChromatic"), "Module 6's own colour filter: chromatic ExG above 0.04, green above red, brightness between 0.08 and 0.95"],
            ["module4", cin("Module4Index"), "Module 4's index (ExG, ExR or VARI) thresholded at module4_threshold"],
            ["file", cin("MaskFile"), "A PNG at mask_path, any non-zero pixel counting as canopy"],
        ], [2.2, 2.6, 6.6]),
        P("The dispatch itself is impure (one variant reads a file), so it lives in the controller as "
          + cin("resolve_canopy_from_source") + " (section 13.3). The functions below are the pure parts."),
        H2("Converting between the two pixel scales"),
        P("Module 4 keeps pixels as " + cin("rgb_vegetation::RgbArray") + " with channels from 0 to 255 in "
          "f64; Module 6 works in 0–1. Two functions convert between them."),
    ]
    s += fn("normalize_rgb", "pub fn normalize_rgb(raw: &rgb_vegetation::RgbArray) -> NormalizedRgb",
            "Divides every channel by 255 and clamps it to 0–1, keeping width and height. [255, 127.5, 0] "
            "becomes [1, 0.5, 0]. The pipeline calls it once per run; the auto filter calls it again on the "
            "same image in the controller.")
    s += fn("denormalize_rgb", "pub fn denormalize_rgb(norm: &NormalizedRgb) -> rgb_vegetation::RgbArray",
            "The inverse: multiplies by 255 and clamps to 0–255. It exists for callers that want to hand a "
            "normalised image back to a Module 4 function; no step of a plugin run uses it.")
    s += [H2("The automatic colour filter")]
    s += fn("is_active_canopy_pixel", "pub fn is_active_canopy_pixel(pixel: &[f64; 3], config: &CanopyFilterConfig) -> bool",
            "The rule for one pixel. All four conditions must hold:",
            extra=[formula("ExG &gt; exg_threshold and G &gt; R and min_brightness &lt; brightness &lt; max_brightness"),
                   P("Chromatic ExG (section 4.2) measures how much greener than grey the pixel is, "
                     "independently of how bright it is; requiring G &gt; R removes yellow-brown soil that "
                     "can still have a small positive ExG; the brightness window drops deep shadow, where "
                     "colours are noise, and specular glare, where they are washed out. Both window limits "
                     "are exclusive. [0.2, 0.6, 0.2] passes; mid-grey [0.5, 0.5, 0.5] has ExG 0 and fails.")])
    s += fn("detect_canopy_chromatic", "pub fn detect_canopy_chromatic(rgb: &NormalizedRgb, config: &CanopyFilterConfig) -> BinaryMask",
            "Maps is_active_canopy_pixel over every pixel and stores " + cin("u8::from(bool)") + ", 1 or 0, in a "
            "mask of the same size.")
    s += [H2("Using Module 4")]
    s += fn("Module4MaskSpec", ["pub struct Module4MaskSpec {", "    pub method: String,   // \"ExG\", \"ExR\" or \"VARI\"",
                                "    pub threshold: f64,   // 0.0 to 1.0", "}"],
            "The two settings a Module 4 index mask needs, bundled so that detect_canopy_module4 keeps to two "
            "arguments.")
    s += fn("detect_canopy_module4", ["pub fn detect_canopy_module4(", "    raw: &rgb_vegetation::RgbArray,",
                                      "    spec: &Module4MaskSpec,", ") -> Result<BinaryMask>"],
            "Calls Module 4 directly: " + cin("calculate_vegetation_index(raw, method)") + " computes the index "
            "per pixel, " + cin("and_then") + " " + cin("apply_threshold(index, threshold)") + " turns it into 0/1, "
            "and the bytes are wrapped in a BinaryMask. Module 4 rejects an unknown method or a threshold "
            "outside 0–1; " + cin("map_err(PluginError::from_module4)") + " turns its error into a Value error. "
            "Because the same functions run inside the Module 4 plugin, a canopy taken this way is exactly "
            "the vegetation that Module 4 would report for the image.")
    s += fn("summarize_module4_metrics", ["pub fn summarize_module4_metrics(", "    raw: &rgb_vegetation::RgbArray,",
                                          "    mask: &BinaryMask,", ") -> Module4Metrics"],
            "Collects Module 4's green statistics for the record: " + cin("count_green_pixels(&mask.data)") +
            " gives the number of canopy pixels, and " + cin("analyze_green_pixels(raw)") + " gives the mean, "
            "standard deviation and maximum of the green channel (0–255).",
            extra=[mk.note("warn", "The green mean, deviation and maximum are computed by Module 4 over "
                           "<i>every</i> pixel of the image, not only the canopy; only the pixel count uses "
                           "the mask. The values are printed by the experiment binary and kept in "
                           "VegetationAnalysisOutput, but they are not written to result.yaml.")])
    s += [H2("Masks from outside")]
    s += fn("validate_mask_dimensions", "pub fn validate_mask_dimensions(mask: BinaryMask, expected: (usize, usize)) -> Result<BinaryMask>",
            "Accepts a mask only when its width and height equal the image's and its data has exactly "
            "width × height bytes; otherwise it fails with “mask is W×H (N px) but the image is W×H”. "
            "It takes the mask by value and hands it back, so it can sit in an and_then chain.")
    s += fn("apply_aoi_selector", "pub fn apply_aoi_selector(canopy: &BinaryMask, selector: &[bool]) -> BinaryMask",
            "Cuts a canopy mask down to an area of interest: each pixel keeps its canopy value where the "
            "selector is true and becomes 0 elsewhere. The selector comes from polygon_pixel_mask "
            "(section 9.2). The original mask is left untouched; a new one is returned.")
    return s


# ---------------------------------------------------------------------------------------
def chapter_greenness():
    s = mk.chapter("6", "Greenness and Colour", "Submodules M6.1 and M6.2: how green the canopy is, pixel "
                   "by pixel, and what its colour looks like as a whole.", "Module 6 · M6.1, M6.2")
    s += [
        mk.H2F("M6.1 Green intensity", _panel(2, 0, "The VARI map of the sample photograph with its colour bar. Non-canopy pixels are drawn in the panel background colour.", width=0.7)),
        P("Green intensity is measured with VARI (section 4.2), which Coswosk et al. (2024) found to "
          "track leaf greenness in RGB imagery while being less sensitive to haze than raw green. "
          "Values near 0.45 are deep, healthy green; values near or below 0 are yellow, brown or grey."),
    ]
    s += fn("calculate_vari_grid", "pub fn calculate_vari_grid(rgb: &NormalizedRgb, canopy: &BinaryMask) -> Vec<f64>",
            "Zips the pixels with the mask and returns one value per pixel in row-major order: pixel_vari for "
            "canopy pixels and exactly 0.0 for the rest. Keeping a full-size grid (instead of a list of canopy "
            "values) lets every later step index it with the same pixel index as the mask and the classes.")
    s += fn("calculate_green_intensity", "pub fn calculate_green_intensity(view: &CanopyView<'_>, method: &str) -> Result<Vec<f64>>",
            "A named entry point for M6.1 that accepts the method by name. Only \"VARI\" (in any letter case) "
            "is supported and leads to calculate_vari_grid; any other name fails with “Unsupported green "
            "intensity method”. The pipeline calls calculate_vari_grid directly, so this function is "
            "the place to add a second index later.")
    s += fn("calculate_mean_canopy_vari", "pub fn calculate_mean_canopy_vari(vari_grid: &[f64], canopy: &BinaryMask) -> f64",
            "Folds (VARI, mask) pairs into a VariAccumulator, which adds only where the mask is set, and "
            "returns sum ÷ count, or 0.0 for an empty canopy. The zeros stored for non-canopy pixels "
            "therefore never pull the mean down. This is <i>mean_vari</i> in result.yaml: 0.154 for the sample.")
    s += [H2("M6.2 Colour characteristics"),
          P("The colour of the canopy is described by the mean and spread of each RGB channel and by its "
            "mean hue and saturation, so that two images, or one field on two dates, can be compared by "
            "more than greenness alone.")]
    s += fn("analyze_color_characteristics", "pub fn analyze_color_characteristics(rgb: &NormalizedRgb, canopy: &BinaryMask) -> ColorStats",
            "Two passes over the canopy pixels, each a fold. The first pass converts every canopy pixel to HSL "
            "and feeds (pixel, HSL) to SpectralMeanAccumulator, which counts the pixels and sums R, G, B, hue "
            "and saturation. If the count is zero it returns ColorStats::zeros(). Otherwise it divides to get "
            "the three channel means.",
            "The second pass feeds (pixel, means) to SpectralVarianceAccumulator, which sums the squared "
            "deviations. The standard deviations are the square root of sum ÷ n: the <i>population</i> deviation, "
            "dividing by n rather than n – 1, which is the right choice when every canopy pixel of the image "
            "is measured rather than sampled.",
            extra=[mk.note("note", "Mean hue is the plain arithmetic mean of the hue angles. Canopy hues lie "
                           "well inside 0–360° (the sample's mean is 96°, a yellowish green), so the "
                           "wrap-around at 0°/360° that would need a circular mean does not arise for "
                           "vegetation.")])
    return s


# ---------------------------------------------------------------------------------------
def chapter_condition():
    s = mk.chapter("7", "Classifying Condition", "Submodule M6.3: how every canopy pixel is given one of "
                   "three condition classes and how the classes are summed up.", "Module 6 · M6.3")
    s += [
        mk.H2F("Three classes from two thresholds", _panel(0, 1, "The condition classes of the sample. Its legend shows the thresholds and the share of each class.", width=0.62)),
        P("The classes are cut from the VARI value of each canopy pixel by two thresholds, "
          "<i>threshold_vigorous</i> (0.25) and <i>threshold_moderate</i> (0.05). Both comparisons are "
          "“at or above”, so a pixel with VARI exactly 0.25 is vigorous and one with exactly 0.05 is "
          "moderate stress."),
        mk.table([
            ["Code", "Class", "Rule", "Map colour (RGBA)"],
            ["3", "Vigorous", "VARI >= 0.25", "46, 160, 67, 210"],
            ["2", "Moderate stress", "0.05 &lt;= VARI &lt; 0.25", "230, 180, 40, 210"],
            ["1", "Severe stress", "VARI &lt; 0.05", "200, 60, 40, 210"],
            ["0", "Non-vegetation", "outside the canopy", "fully transparent"],
        ], [1.0, 2.6, 3.4, 3.4]),
    ]
    s += fn("make_condition_classifier", "pub fn make_condition_classifier(thresholds: ConditionThresholds) -> impl Fn((u8, f64)) -> ConditionClass",
            "Returns a closure that captures the thresholds and maps one (mask flag, VARI) pair to a class: "
            "a zero mask flag is NonVegetation whatever the VARI; otherwise the value is tested against "
            "vigorous, then moderate. Building the closure once and mapping it over millions of pixels keeps "
            "the per-pixel work to two comparisons.")
    s += fn("classify_condition_grid", ["pub fn classify_condition_grid(", "    grid_and_canopy: (&[f64], &BinaryMask),",
                                        "    thresholds: ConditionThresholds,", ") -> Vec<u8>"],
            "Zips the mask with the VARI grid, maps the classifier and then " + cin("ConditionClass::code") +
            ", giving one byte per pixel. For VARI [0.30, 0.10, 0.01, 0.50] and mask [1, 1, 1, 0] the "
            "result is [3, 2, 1, 0]: the last pixel is green but not canopy.")
    s += fn("stats_from_accumulator", "pub fn stats_from_accumulator(acc: &ConditionAccumulator) -> ConditionStats",
            "Turns the four counts of a ConditionAccumulator into ConditionStats, adding the three "
            "percentages of the canopy. An empty canopy gives ConditionStats::empty(). The function is shared "
            "by the whole-image statistics and by every plot (section 10.2), so both use the same formula.")
    s += fn("summarize_condition_stats", "pub fn summarize_condition_stats(classes: &[u8], canopy: &BinaryMask) -> ConditionStats",
            "Folds (mask, class) pairs into a ConditionAccumulator and converts the result.")
    s += fn("classify_vegetation_condition", ["pub fn classify_vegetation_condition(", "    grid_and_canopy: (&[f64], &BinaryMask),",
                                              "    thresholds: ConditionThresholds,", ") -> (Vec<u8>, ConditionStats)"],
            "The M6.3 entry used by the pipeline: classify_condition_grid followed by "
            "summarize_condition_stats, returned as a pair. For VARI [0.30, 0.25, 0.10, 0.05, 0.0] on a full "
            "canopy the classes are [3, 3, 2, 2, 1] and the vigorous share is 40 %.")
    s += fn("dominant_condition", "pub fn dominant_condition(stats: &ConditionStats) -> &'static str",
            "Names the class with the most canopy pixels, or \"none\" for an empty canopy. Ties go to the "
            "healthier class: vigorous wins a tie with either other class, and moderate stress wins a tie "
            "with severe stress. The sample's dominant condition is moderate_stress (58.4 %).")
    return s


# ---------------------------------------------------------------------------------------
def chapter_symptoms():
    s = mk.chapter("8", "Yellowing and Browning", "Submodules M6.4 and M6.5: finding chlorotic and necrotic "
                   "leaves inside the canopy by their colour.", "Module 6 · M6.4, M6.5")
    s += [
        P("Yellowing and browning are both detected with a predicate built from a filter, as in M6.3, and "
          "both are computed only inside the canopy. They are independent of the condition classes and of "
          "each other: one pixel can be moderate stress and yellow, or even yellow and brown at once."),
        mk.H2F("M6.4 Yellowing", _panel(1, 1, "Yellowing detected in the sample: chlorotic canopy pixels tinted yellow over a darkened photograph.", width=0.62)),
        P("<i>Chlorosis</i>, the loss of chlorophyll, shifts a leaf's hue from green towards yellow. "
          "Following Coswosk et al. (2024) the plugin marks a canopy pixel as yellowing when its hue falls "
          "in a yellow window and it is saturated enough not to be grey:"),
        formula("yellowing_hue_min &lt;= hue &lt;= yellowing_hue_max and saturation &gt; yellowing_sat_min"),
        P("With the defaults the window is 50° to 75°, inclusive at both ends, and the saturation must "
          "exceed 0.20. Pure green sits at 120°, so healthy foliage stays well outside."),
    ]
    s += fn("make_yellowing_predicate", "pub fn make_yellowing_predicate(filter: YellowingFilter) -> impl Fn((u8, &[f64; 3])) -> u8",
            "Returns a closure over (mask flag, pixel) that gives 0 outside the canopy and otherwise converts "
            "the pixel with rgb_to_hsl and applies the rule above, returning 1 or 0. [0.8, 0.8, 0.2] (hue 60°) "
            "is 1; [0.2, 0.8, 0.2] (hue 120°) is 0.")
    s += fn("detect_yellowing", "pub fn detect_yellowing(view: &CanopyView<'_>, filter: &YellowingFilter) -> (BinaryMask, f64)",
            "Maps the predicate over the canopy and pixels, wraps the result in a mask of the image's size and "
            "returns it with canopy_hit_percentage, the share of the canopy that is yellowing.")
    s += [
        mk.H2F("M6.5 Browning", _panel(2, 1, "Browning detected in the sample: necrotic canopy pixels tinted orange.", width=0.62)),
        P("Dry or dead tissue, <i>necrosis</i>, turns brown: red rises above blue and comes close to green. "
          "Following Matyukira and Mhangara (2025) a canopy pixel is marked as browning when both hold:"),
        formula("RBVI &gt; browning_min_rbvi and R &gt; browning_r_g_ratio × G"),
        P("With the defaults RBVI must exceed 0.15 and red must exceed 0.9 × green. The second condition "
          "is what separates brown from a warm green: a sunlit leaf can have a high RBVI, but its red stays "
          "well below its green."),
    ]
    s += fn("make_browning_predicate", "pub fn make_browning_predicate(filter: BrowningFilter) -> impl Fn((u8, &[f64; 3])) -> u8",
            "The closure for one (mask flag, pixel) pair: 0 outside the canopy, otherwise 1 when both "
            "conditions hold. [0.6, 0.4, 0.2] (RBVI 0.5, red 1.5 × green) is 1; [0.2, 0.6, 0.2] is 0.")
    s += fn("detect_browning", "pub fn detect_browning(view: &CanopyView<'_>, filter: &BrowningFilter) -> (BinaryMask, f64)",
            "Same shape as detect_yellowing, with the browning predicate. The sample's browning share is "
            "12.71 %, much of it in the dry grass between the buildings.")
    s.append(mk.note("warn", "Both symptoms can only be found inside the canopy mask. A leaf that is so "
                     "brown that it fails the canopy test (G &gt; R in the automatic filter) is excluded "
                     "before M6.5 sees it, so browning measures discolouration of tissue that is still "
                     "classed as vegetation. The browning share is therefore a lower bound on dead "
                     "material in the scene."))
    return s


# ---------------------------------------------------------------------------------------
def chapter_georef():
    s = mk.chapter("9", "Placing the Image on the Map", "How the plugin finds the ground extent of a photograph "
                   "and tests which pixels fall inside a polygon.", "Module 6 · domain/georef.rs")
    s += [
        H2("Why georeferencing matters here"),
        P("Areas of interest and plots are drawn on the map in longitude and latitude, but the analysis works "
          "on pixels. To cut either out of the image, the plugin needs the image's bounds: the longitude and "
          "latitude of its edges. Without bounds the analysis still runs over the whole image, but the AOI "
          "and the plots are ignored with a warning, and no GeoJSON is written."),
        P("The functions below delegate the geometry to Module 4 (" + cin("rgb_vegetation") + ") so that the "
          "two plugins place the same photograph in the same place."),
    ]
    s += fn("bounds_from_geometry", "pub fn bounds_from_geometry(geometry: &Value) -> Result<GeoBounds>",
            "Computes the bounding box of a GeoJSON Polygon with " + cin("rgb_vegetation::calculate_bounds_from_geometry") +
            " and checks that four numbers came back. A triangle with corners (1, 2), (3, 0.5), (2, 4) gives "
            "[1, 0.5, 3, 4].")
    s += fn("resolve_gsd", "pub fn resolve_gsd(metadata: &Value, image_dims: (usize, usize)) -> Option<f64>",
            "Estimates the <i>ground sample distance</i>, metres per pixel, from the flight metadata. The "
            "altitude is relative_altitude, or altitude if that is missing; without a positive, finite "
            "altitude there is no GSD. With a positive focal_length_35mm it uses Module 4's "
            + cin("calculate_gsd") + ":",
            extra=[formula("GSD = altitude × 43.27 / (focal_length_35mm × sqrt(width² + height²))"),
                   P("where 43.27 mm is the diagonal of a 35 mm frame. Without a focal length it uses "
                     + cin("calculate_gsd_from_hfov") + " with the assumed 60° field of view: ground width "
                     "2 × altitude × tan(30°) divided by the image width. A result that is not positive and "
                     "finite is dropped.")])
    s += fn("bounds_from_gps_metadata", "pub fn bounds_from_gps_metadata(metadata: &Value, image_dims: (usize, usize)) -> Option<GeoBounds>",
            "Centres the image on the GPS position in the metadata (gps.lat, gps.lon) and spreads it by the "
            "GSD with " + cin("rgb_vegetation::calculate_bounds_from_gps") + ": half the ground height over "
            "111 320 m per degree of latitude, half the ground width over the same figure times cos(latitude). "
            "This assumes a nadir photograph with north up, which is why an explicit image_bounds is "
            "preferred when one is known.")
    s += fn("bounds_from_aoi", "pub fn bounds_from_aoi(payload: &Value) -> Option<GeoBounds>",
            "Uses the AOI as the image extent: first as a GeoJSON polygon through bounds_from_geometry, then, "
            "if that fails, as a plain four-number bounding box in " + cin("aoi.geometry.coordinates") + ". "
            "This is the case when Module 3 clips an orthomosaic to an AOI and runs the plugin on the clip.")
    s += fn("resolve_bounds", "pub fn resolve_bounds(payload: &Value, image_dims: (usize, usize)) -> Option<GeoBounds>",
            "The order in which the sources are tried, written as one " + cin("or_else") + " chain:",
            extra=mk.steps([
                "an explicit <i>image_bounds</i> parameter (parse_bounds_override, section 4.4);",
                "the AOI of the payload (bounds_from_aoi);",
                "GPS and altitude from " + cin("target.metadata") + " (bounds_from_gps_metadata).",
            ]) + [P("The first that succeeds wins; when none does the result is None and the run continues "
                    "without georeference.")])
    s += [H2("Pixels inside a polygon")]
    s += fn("point_in_polygon", "pub fn point_in_polygon(point: GeoPoint, ring: &[(f64, f64)]) -> bool",
            "The even–odd <i>ray-casting</i> test: a horizontal ray from the point crosses the polygon's "
            "edges an odd number of times exactly when the point is inside. The edges are built without "
            "indices by zipping the ring with itself shifted by one (" + cin("ring.iter().cycle().skip(len - 1)") +
            "), which pairs every vertex with the one before it and closes the ring. A fold flips a boolean at "
            "each crossing.",
            "An edge counts when its two ends lie on opposite sides of the point's latitude and the crossing "
            "longitude lies east of the point. Rings with fewer than three vertices contain nothing.")
    s += fn("pixel_center_geo (private)", "fn pixel_center_geo(extent: &RasterExtent, coord: (usize, usize)) -> GeoPoint",
            "The longitude and latitude of the centre of pixel (x, y): x + 0.5 of the width from the west "
            "edge, y + 0.5 of the height down from the north edge. Latitude decreases with y because image "
            "rows run from north to south.")
    s += fn("polygon_pixel_mask", "pub fn polygon_pixel_mask(extent: &RasterExtent, ring: &[(f64, f64)]) -> Vec<bool>",
            "Tests the centre of every pixel, in row-major order via cartesian, and returns one boolean per "
            "pixel. This selector is what apply_aoi_selector and evaluate_plot consume. On a 4 × 4 raster "
            "over [0, 0, 4, 4] the square (0, 0)–(2, 2) selects four pixels.",
            extra=[mk.note("note", "The selector costs one point-in-polygon test per pixel and per polygon: "
                           "about 10.5 million tests for the sample photograph, for the AOI and again for each "
                           "plot. The sample run with two plots took 1.7 seconds in a release build.")])
    return s


# ---------------------------------------------------------------------------------------
def chapter_zones():
    s = mk.chapter("10", "Zones and Plots", "Submodules M6.6 and M6.7: where in the image the condition "
                   "changes, and how field plots compare with each other.", "Module 6 · M6.6, M6.7")
    s += [
        mk.H2F("M6.6 Condition zonation", mk.figure(
            "zonation.jpg",
            "The 4 × 4 zonation of the sample: condition map over the photograph, each cell labelled with its "
            "id, dominant class and that class's share of the cell's canopy.")),
        P("Zonation splits the image into grid_size × grid_size cells (4 × 4 by default) and counts the "
          "classes in each, so that a map can show where a field is healthy and where it is stressed. "
          "Each cell becomes one polygon in the zonation GeoJSON (section 12.2)."),
    ]
    s += fn("axis_bounds (private)", "fn axis_bounds(total: usize, parts: (usize, usize)) -> (usize, usize)",
            "The pixel range [start, end) of part <i>index</i> of <i>grid_size</i> along one axis: "
            "index × total ÷ grid_size to (index + 1) × total ÷ grid_size, in integer arithmetic. The ranges "
            "touch without gaps or overlaps and their sizes differ by at most one pixel, so every pixel "
            "belongs to exactly one cell even when the size does not divide evenly.")
    s += fn("summarize_grid_cell (private)", "fn summarize_grid_cell(ctx: &CanopyContext<'_>, loc: (&GridSpec, GridCoord)) -> GridCell",
            "Computes the cell's rectangle from axis_bounds, walks its pixels with cartesian, looks up the "
            "canopy flag and class code of each and folds them into a ConditionAccumulator. The GridCell "
            "keeps the rectangle, the total and canopy pixel counts and the three class counts.")
    s += fn("generate_zonation", "pub fn generate_zonation(ctx: &CanopyContext<'_>, grid_size: usize) -> Result<Vec<GridCell>>",
            "Rejects a grid_size of 0 or above MAX_GRID_SIZE (64) and an image with no pixels, then summarises "
            "every (row, col) of the grid in row-major order. A 7 × 5 image with grid_size 3 gives nine cells.",
            extra=[mk.note("note", "The manifest limits <i>grid_size</i> to 1–32, and the contract check of "
                           "section 13.2 enforces that before the pipeline runs. The limit of 64 in the code is "
                           "a second guard for callers of the library, such as tests and the experiment "
                           "binary.")])
    s += fn("cell_dominant", "pub fn cell_dominant(cell: &GridCell) -> (&'static str, f64)",
            "The dominant class of one cell and its share of the cell's canopy, or (\"none\", 0.0) for a cell "
            "without canopy. A cell with 2 vigorous, 6 moderate and 2 severe pixels gives "
            "(\"moderate_stress\", 60.0).",
            extra=[mk.note("warn", "Ties are broken differently from dominant_condition (section 7.1). "
                           "This function uses Rust's <i>max_by_key</i>, which returns the <i>last</i> of "
                           "equal maxima, so a cell with equal vigorous and severe counts is labelled "
                           "severe_stress, while the same counts for a whole image or a plot give vigorous. "
                           "Exact ties are rare on real images but easy to produce in tests.")])
    s += [H2("M6.7 Plot comparison"),
          P("A plot is a field polygon drawn by the user and passed in the <i>plots</i> parameter. For each "
            "plot that overlaps the image the plugin reports the mean VARI and class shares inside it, then "
            "ranks the plots by mean VARI to name the healthiest and the most stressed.")]
    s += fn("evaluate_plot", "pub fn evaluate_plot(ctx: &CanopyContext<'_>, query: &PlotQuery<'_>) -> PlotResult",
            "Zips the plot's selector with (mask, class, VARI) for every pixel and folds into a "
            "PlotAccumulator. Selected pixels count towards total_pixels; selected canopy pixels add their "
            "VARI and class. The class shares come from stats_from_accumulator and the label from "
            "dominant_condition, so a plot is summarised by exactly the rules of the whole image. Mean VARI "
            "is 0.0 for a plot with no canopy.")
    s += fn("rank_plots_descending", "pub fn rank_plots_descending(plots: &[PlotResult]) -> Vec<&PlotResult>",
            "Orders plots from the highest mean VARI to the lowest without sorting in place: each plot is "
            "inserted into a BTreeMap under the key (Reverse(sortable_f64_key(mean_vari)), position), and the "
            "map's values are read back in key order. The position in the key keeps plots with equal VARI in "
            "their input order. The result borrows the plots instead of cloning them.")
    s += fn("compare_plots", "pub fn compare_plots(plots: &[PlotResult]) -> (Option<String>, Option<String>)",
            "The first and last plot ids of the ranking: <i>highest_plot_id</i> and <i>lowest_plot_id</i> in "
            "result.yaml. With no plots both are None; with one plot both name it. In the sample run South "
            "(mean VARI 0.160) is highest and North (0.149) lowest.")
    return s


# ---------------------------------------------------------------------------------------
def chapter_pipeline():
    s = mk.chapter("11", "The Analysis Pipeline", "How analyze_vegetation_scene chains every submodule into "
                   "one pure function from an image and its settings to a complete result.", "Module 6 · domain/pipeline.rs")
    s += [mk.H2F("Data flow", pipeline_diagram())]
    s += fn("analyze_vegetation_scene", "pub fn analyze_vegetation_scene(input: &AnalysisInput<'_>) -> Result<VegetationAnalysisOutput>",
            "The whole of Module 6's analysis, with no file access. It is called by the plugin controller "
            "and, for each photograph, by the experiment binary. The steps, in source order:")
    s += mk.steps([
        "Reject an image of width or height 0 (“image has no pixels”).",
        "When bounds are given, form the RasterExtent (bounds plus pixel size).",
        "When both an AOI ring and an extent exist, build the AOI selector with polygon_pixel_mask; the "
        "<i>effective canopy</i> is the canopy cut by it (apply_aoi_selector), or the canopy unchanged.",
        "Prepare the warnings “no georeference available; vector artifacts omitted” (no bounds) and "
        "“AOI ignored because the image has no georeference” (an AOI that could not be applied).",
        "normalize_rgb, then M6.1: calculate_vari_grid and calculate_mean_canopy_vari on the effective canopy.",
        "M6.2: analyze_color_characteristics.",
        "M6.3: classify_vegetation_condition with the configured thresholds, then dominant_condition.",
        "M6.4 and M6.5 on one CanopyView: detect_yellowing and detect_browning. Then "
        "summarize_module4_metrics.",
        "Form one CanopyContext (canopy, VARI grid, classes) and run M6.6 generate_zonation (which can "
        "fail on an invalid grid size) and M6.7 evaluate_all_plots, then compare_plots.",
        "total_pixels is the number of pixels inside the AOI when one was applied, otherwise "
        "width × height; vegetation_pixels is the canopy count of M6.3; coverage is their safe percentage.",
        "Chain the two prepared warnings with the plot warnings and move every value into "
        "VegetationAnalysisOutput.",
    ])
    s.append(mk.note("note", "Because the AOI is applied to the canopy mask rather than to the image, every "
                     "later step still runs over the full pixel grid; pixels outside the AOI simply are not "
                     "canopy. This keeps all grids the same size, so the PNG layers line up with the "
                     "original photograph whether or not an AOI was used."))
    s += [H2("Evaluating all plots")]
    s += fn("evaluate_all_plots (private)", ["fn evaluate_all_plots(", "    ctx: &CanopyContext<'_>,",
                                             "    input_and_extent: (&AnalysisInput<'_>, Option<&RasterExtent>),",
                                             ") -> EvaluatedPlots"],
            "Without an extent it returns no plots, and the warning “plots ignored because the image has no "
            "georeference” if any were requested. With an extent it maps each PlotRequest to a "
            "Result: Ok((PlotResult, ring entry)) when its selector marks at least one pixel, or "
            "Err(“plot 'id' does not overlap the image extent”).",
            "One " + cin("partition(Result::is_ok)") + " splits successes from misses; the successes are "
            "unzipped into the plot results and the rings kept for GeoJSON, the misses become warnings. "
            "A plot outside the image therefore never fails the run. The private struct EvaluatedPlots "
            "carries the three lists back.")
    return s
