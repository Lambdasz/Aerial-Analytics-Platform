"""Diagrams of the Module 6 code guidebook, drawn with the technical reference's helpers."""

from PIL import Image, ImageDraw

from diagrams import HAIR, INK, NAVY, RUST, W, _arrow, _font, _save, _wrap

TINT = "#f3f0e8"
_probe = ImageDraw.Draw(Image.new("RGB", (10, 10)))


def _label(d, xy, text, size=22, color=RUST):
    d.text(xy, text, fill=color, font=_font(size, True))


def _height(w, title, body, ts=25, bs=21):
    """Height a box of width w needs for its title and body."""
    tl = _wrap(_probe, title, _font(ts, True), w - 36)
    bl = _wrap(_probe, body, _font(bs), w - 36) if body else []
    return 16 + len(tl) * (ts + 6) + (8 + len(bl) * (bs + 6) if bl else 0) + 14


def _mbox(d, rect, title, body="", fill="#ffffff", ts=25, bs=21):
    """A box sized by rect (x1, y1, x2, y2); text is wrapped inside and never runs past y2."""
    x1, y1, x2, y2 = rect
    d.rounded_rectangle(rect, radius=16, fill=fill, outline=NAVY, width=3)
    y = y1 + 14
    for line in _wrap(d, title, _font(ts, True), x2 - x1 - 36):
        d.text((x1 + 18, y), line, fill=NAVY, font=_font(ts, True)); y += ts + 6
    if body:
        y += 8
        for line in _wrap(d, body, _font(bs), x2 - x1 - 36):
            d.text((x1 + 18, y), line, fill=INK, font=_font(bs)); y += bs + 6


def _fit(x1, y1, x2, title, body="", ts=25, bs=21):
    return (x1, y1, x2, y1 + _height(x2 - x1, title, body, ts, bs))


def layer_diagram():
    shell = [((60, 470), "bin/main.rs · bin/experiment.rs", "Entry points: parse arguments, choose an action, set the exit code."),
             ((520, 1440), "controllers/", "cli_controller (pure argument parsing) · plugin_controller (Module 2 contract, progress) · io_adapter (images, masks, YAML, PNG, GeoJSON, CSV)")]
    core1 = [((60, 720), "domain/", "adapter · greenness (M6.1) · spectral (M6.2) · condition (M6.3) · yellowing (M6.4) · browning (M6.5) · georef · zonation (M6.6, M6.7) · pipeline"),
             ((780, 1440), "views/", "yaml_view (result.yaml, healthcheck, progress, CSV) · geojson_view · raster_view · panel_view")]
    core2 = [((60, 720), "utils/", "math · color · grid · params"),
             ((780, 1440), "models/", "constants · domain types · accumulators · spatial · error")]

    def row_h(row):
        return max(_height(x2 - x1, t, b) for (x1, x2), t, b in row)

    h1, h2, h3 = row_h(shell), row_h(core1), row_h(core2)
    y_shell = 125
    y_core_top = y_shell + h1 + 40
    y_c1 = y_core_top + 25
    y_c2 = y_c1 + h2 + 40
    y_core_bot = y_c2 + h3 + 55
    y_m4 = y_core_bot + 50
    h4 = _height(660, "rgb_vegetation  (Module 4 crate)", "image loading, index masks, green statistics, GSD and bounds")
    total = y_m4 + h4 + 30

    def paint(d):
        _label(d, (35, 20), "CRATE vegetation_condition · LAYERS AND DEPENDENCIES", 25)
        d.rectangle((30, 70, W - 30, y_shell + h1 + 18), fill=TINT, outline=HAIR, width=2)
        _label(d, (48, 82), "IMPERATIVE SHELL  (reads and writes disk, prints to stdout)", 21, NAVY)
        for (x1, x2), t, b in shell:
            _mbox(d, (x1, y_shell, x2, y_shell + h1), t, b)
        d.rectangle((30, y_core_top, W - 30, y_core_bot), fill="#ffffff", outline=HAIR, width=2)
        _label(d, (48, y_core_bot - 38), "FUNCTIONAL CORE  (pure: same input, same output, no I/O)", 21, NAVY)
        for (x1, x2), t, b in core1:
            _mbox(d, (x1, y_c1, x2, y_c1 + h2), t, b)
        for (x1, x2), t, b in core2:
            _mbox(d, (x1, y_c2, x2, y_c2 + h3), t, b)
        _mbox(d, (420, y_m4, 1080, y_m4 + h4), "rgb_vegetation  (Module 4 crate)",
              "image loading, index masks, green statistics, GSD and bounds", fill=TINT)
        _arrow(d, (265, y_shell + h1), (265, y_c1))
        _arrow(d, (980, y_shell + h1), (980, y_c1))
        _arrow(d, (720, y_c1 + h2 // 2), (780, y_c1 + h2 // 2))
        _arrow(d, (390, y_c1 + h2), (390, y_c2)); _arrow(d, (1110, y_c1 + h2), (1110, y_c2))
        _arrow(d, (750, y_c1 + h2), (750, y_m4))
        # the shell also calls Module 4 (image loading): routed down the right margin
        d.line([(1440, y_shell + h1 // 2), (1475, y_shell + h1 // 2), (1475, y_m4 + h4 // 2)], fill=NAVY, width=3)
        _arrow(d, (1475, y_m4 + h4 // 2), (1080, y_m4 + h4 // 2), color=NAVY, width=3)
    return _save("layers.png", total, paint,
                 "Layers of the crate. Arrows point from a caller to what it uses; nothing in the core calls the shell.")


def flow_diagram():
    rows = [
        ("main.rs  →  parse_main_cli", "MainCliAction::Execute { input, output }"),
        ("run_analysis(input, output)", "starts the clock; any error becomes a failure result.yaml and exit code 1"),
        ("read_yaml_payload", "file → serde_json::Value (must be a mapping)"),
        ("execute_payload  ·  10 % loading_image", "validate_parameters → load_raw_image (Module 4 loader with the JPEG check)"),
        ("25 % isolating_canopy", "parse_canopy_source → resolve_canopy_from_source · parse_pipeline_config · resolve_bounds · aoi_ring · parse_plot_requests"),
        ("55 % analyzing_condition", "analyze_vegetation_scene(AnalysisInput): the pure pipeline M6.1 to M6.7"),
        ("85 % writing_artifacts", "write_plugin_artifacts → 3 PNG layers; zonation and plot GeoJSON when georeferenced"),
        ("100 % completed", "build_execution_result_value → write_yaml_file(result.yaml) · exit code 0"),
    ]
    gap = 34
    hs = [_height(1380, t, b) for t, b in rows]
    total = 80 + sum(hs) + gap * (len(rows) - 1) + 25

    def paint(d):
        _label(d, (35, 20), "main --input payload.yaml --output result.yaml · ONE RUN", 25)
        y = 80
        for i, ((t, b), h) in enumerate(zip(rows, hs)):
            if i:
                _arrow(d, (750, y - gap + 2), (750, y - 2))
            _mbox(d, (60, y, 1440, y + h), t, b, fill=TINT if i >= 3 else "#ffffff")
            y += h + gap
    return _save("flow.png", total, paint,
                 "One plugin run from the command line to result.yaml. Shaded steps happen inside execute_payload; the percentages are the PROGRESS lines printed on stdout.")


def pipeline_diagram():
    top = [((40, 420), "AnalysisInput", "raw_rgb · canopy · config · bounds · AOI · plots"),
           ((480, 940), "AOI selector", "polygon_pixel_mask, when bounds and an AOI exist"),
           ((1000, 1460), "Effective canopy", "apply_aoi_selector, or the canopy unchanged")]
    right = [("M6.1 calculate_vari_grid", "VARI per canopy pixel → mean_vari"),
             ("M6.2 analyze_color_characteristics", "mean and std of R, G, B · mean hue and saturation"),
             ("M6.3 classify_vegetation_condition", "class codes 0–3 · ConditionStats → dominant"),
             ("M6.4 detect_yellowing · M6.5 detect_browning", "symptom masks and their % of the canopy"),
             ("summarize_module4_metrics", "green pixel count and Module 4 statistics")]
    bottom = [((40, 720), "M6.6 generate_zonation", "grid_size × grid_size GridCell counts"),
              ((780, 1440), "M6.7 evaluate_all_plots · compare_plots", "PlotResult per overlapping plot · highest and lowest")]
    ht = max(_height(x2 - x1, t, b) for (x1, x2), t, b in top)
    hr = [_height(920, t, b) for t, b in right]
    hb = max(_height(x2 - x1, t, b) for (x1, x2), t, b in bottom)
    y_top = 70
    y_norm = y_top + ht + 50
    gap = 22
    y_r = [y_norm]
    for h in hr[:-1]:
        y_r.append(y_r[-1] + h + gap)
    y_bus = y_r[-1] + hr[-1] + 40
    y_b = y_bus + 30
    ho = _height(900, "VegetationAnalysisOutput", "every grid, mask, statistic and warning of the image")
    y_o = y_b + hb + 45
    total = y_o + ho + 25

    def paint(d):
        _label(d, (35, 20), "analyze_vegetation_scene · DATA FLOW", 25)
        for (x1, x2), t, b in top:
            _mbox(d, (x1, y_top, x2, y_top + ht), t, b)
        _arrow(d, (420, y_top + ht // 2), (480, y_top + ht // 2))
        _arrow(d, (940, y_top + ht // 2), (1000, y_top + ht // 2))
        hn = _height(380, "normalize_rgb", "0–255 → 0–1")
        _mbox(d, (40, y_norm, 420, y_norm + hn), "normalize_rgb", "0–255 → 0–1")
        _arrow(d, (230, y_top + ht), (230, y_norm))
        # the effective canopy runs down the left of the stack
        d.line([(1230, y_top + ht), (1230, y_top + ht + 25), (490, y_top + ht + 25), (490, y_r[-1] + hr[-1] // 2)],
               fill=RUST, width=3)
        for (t, b), y, h in zip(right, y_r, hr):
            _mbox(d, (540, y, 1460, y + h), t, b)
            _arrow(d, (490, y + h // 2), (540, y + h // 2), width=3)
        d.line([(420, y_norm + hn // 2), (490, y_norm + hn // 2)], fill=RUST, width=3)
        # classes of M6.3 feed zonation and plots: routed along the right margin, then a bus
        y3 = y_r[2] + hr[2] // 2
        d.line([(1460, y3), (1485, y3), (1485, y_bus), (380, y_bus)], fill=NAVY, width=3)
        _arrow(d, (380, y_bus), (380, y_b), color=NAVY, width=3)
        _arrow(d, (1110, y_bus), (1110, y_b), color=NAVY, width=3)
        for (x1, x2), t, b in bottom:
            _mbox(d, (x1, y_b, x2, y_b + hb), t, b)
        _mbox(d, (300, y_o, 1200, y_o + ho), "VegetationAnalysisOutput",
              "every grid, mask, statistic and warning of the image", fill=TINT)
        _arrow(d, (380, y_b + hb), (520, y_o)); _arrow(d, (1110, y_b + hb), (980, y_o))
    return _save("pipeline.png", total, paint,
                 "Data flow inside analyze_vegetation_scene. The effective canopy feeds every submodule; the class codes of M6.3 (navy) also feed zonation and the plot evaluation.")
