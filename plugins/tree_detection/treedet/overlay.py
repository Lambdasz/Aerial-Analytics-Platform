"""Annotated PNG image rendering and YAML configuration loading for Module 7."""

import os
from collections.abc import Mapping, Sequence
from typing import Any

from .area import parse_polygons
from .detectors import _require
from .errors import PluginExecutionError
from .location import geo_to_pixel
from .models import GeoCoordinate, ImageGeoreference, TreeDetection

PLUGIN_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_CONFIG_PATH = os.path.join(PLUGIN_DIR, "config.yaml")

DEFAULT_OVERLAY_STYLE: dict[str, Any] = {
    "box_color_bgr": [55, 195, 55],
    "dry_box_color_bgr": [30, 140, 255],
    "dry_green_ratio_threshold": 0.22,
    "center_color_bgr": [0, 230, 255],
    "aoi_color_bgr": [0, 180, 255],
    "label_bg_bgr": [20, 20, 20],
    "label_fg_bgr": [255, 255, 255],
    "line_thickness": 3,
    "show_confidence": True,
    "show_summary_bar": True,
}


def load_config(path: str = DEFAULT_CONFIG_PATH) -> dict[str, Any]:
    """Load and validate Module 7 YAML configuration."""
    yaml = _require("yaml", "install it with 'pip install pyyaml'")
    try:
        with open(path, "r", encoding="utf-8") as handle:
            data = yaml.safe_load(handle)
    except OSError as exc:
        raise PluginExecutionError(f"Cannot read YAML config '{path}': {exc}") from exc
    except yaml.YAMLError as exc:
        raise PluginExecutionError(f"Invalid YAML syntax in '{path}': {exc}") from exc
    if not isinstance(data, dict) or "overlay" not in data or "detection" not in data:
        raise PluginExecutionError(
            f"YAML config '{path}' must be a mapping containing 'detection' and 'overlay'"
        )
    return data


def _color(style: Mapping[str, Any], key: str) -> tuple[int, int, int]:
    vals = style.get(key, DEFAULT_OVERLAY_STYLE[key])
    return (int(vals[0]), int(vals[1]), int(vals[2]))


def render_detection_overlay(
    image_path: str,
    detections: Sequence[TreeDetection],
    georef: ImageGeoreference,
    output_path: str,
    *,
    model_name: str = "",
    aoi_geometry: Mapping[str, Any] | None = None,
    overlay_style: Mapping[str, Any] | None = None,
) -> str:
    """Draw detected crown boxes, confidence scores, and AOI onto a copy of the source image."""
    np = _require("numpy")
    cv2 = _require("cv2")

    canvas = cv2.imread(image_path, cv2.IMREAD_COLOR)
    if canvas is None:
        raise PluginExecutionError(f"Cannot read source image for overlay: {image_path}")

    style = {**DEFAULT_OVERLAY_STYLE, **(overlay_style or {})}
    height, width = canvas.shape[:2]
    scale = max(1.0, min(width, height) / 1200.0)
    thickness = max(2, int(round(int(style["line_thickness"]) * scale)))
    font = cv2.FONT_HERSHEY_SIMPLEX
    font_scale = 0.55 * scale
    font_thickness = max(1, int(round(1.4 * scale)))

    box_color = _color(style, "box_color_bgr")
    dry_box_color = _color(style, "dry_box_color_bgr")
    dry_green_ratio = float(style.get("dry_green_ratio_threshold", 0.15))
    center_color = _color(style, "center_color_bgr")
    aoi_color = _color(style, "aoi_color_bgr")
    label_bg = _color(style, "label_bg_bgr")
    label_fg = _color(style, "label_fg_bgr")

    if aoi_geometry is not None:
        for polygon in parse_polygons(aoi_geometry):
            for ring in polygon:
                pts = [
                    [int(round(px)), int(round(py))]
                    for lon, lat in ring
                    for px, py in (geo_to_pixel(GeoCoordinate(latitude=lat, longitude=lon), georef),)
                ]
                cv2.polylines(
                    canvas, [np.array(pts, dtype=np.int32)], True, aoi_color, thickness + 1
                )

    def _is_dry_canopy(x1: int, y1: int, x2: int, y2: int) -> bool:
        cx1, cy1 = max(0, x1), max(0, y1)
        cx2, cy2 = min(width, x2), min(height, y2)
        if cx2 <= cx1 or cy2 <= cy1:
            return False
        dx, dy = int((cx2 - cx1) * 0.2), int((cy2 - cy1) * 0.2)
        core = canvas[
            max(cy1, cy1 + dy) : max(cy1 + 1, cy2 - dy),
            max(cx1, cx1 + dx) : max(cx1 + 1, cx2 - dx),
        ]
        if core.size == 0:
            return False
        hsv = cv2.cvtColor(core, cv2.COLOR_BGR2HSV)
        h_ch, s_ch, v_ch = hsv[:, :, 0], hsv[:, :, 1], hsv[:, :, 2]
        green_ratio = float(((h_ch >= 28) & (h_ch <= 95) & (s_ch >= 40) & (v_ch >= 25)).mean())
        return green_ratio < dry_green_ratio

    classified: list[tuple[TreeDetection, bool]] = [
        (
            det,
            _is_dry_canopy(
                int(round(det.bbox.x_min)),
                int(round(det.bbox.y_min)),
                int(round(det.bbox.x_max)),
                int(round(det.bbox.y_max)),
            ),
        )
        for det in detections
    ]

    if classified:
        tint = canvas.copy()
        for det, is_dry in classified:
            x1, y1 = int(round(det.bbox.x_min)), int(round(det.bbox.y_min))
            x2, y2 = int(round(det.bbox.x_max)), int(round(det.bbox.y_max))
            cv2.rectangle(tint, (x1, y1), (x2, y2), dry_box_color if is_dry else box_color, -1)
        cv2.addWeighted(tint, 0.14, canvas, 0.86, 0, canvas)

    for det, is_dry in classified:
        x1, y1 = int(round(det.bbox.x_min)), int(round(det.bbox.y_min))
        x2, y2 = int(round(det.bbox.x_max)), int(round(det.bbox.y_max))
        cx, cy = int(round((x1 + x2) / 2)), int(round((y1 + y2) / 2))
        color = dry_box_color if is_dry else box_color
        cv2.rectangle(canvas, (x1, y1), (x2, y2), color, thickness, cv2.LINE_AA)
        cv2.circle(canvas, (cx, cy), max(3, thickness + 1), center_color, -1, cv2.LINE_AA)

        if style.get("show_confidence", True):
            label = f"Dry {det.confidence:.2f}" if is_dry else f"{det.confidence:.2f}"
            (tw, th), _ = cv2.getTextSize(label, font, font_scale, font_thickness)
            ly = max(th + 6, y1 - 4)
            cv2.rectangle(canvas, (x1, ly - th - 4), (x1 + tw + 6, ly + 2), label_bg, -1)
            cv2.putText(
                canvas, label, (x1 + 3, ly - 2), font, font_scale, label_fg, font_thickness, cv2.LINE_AA
            )

    if style.get("show_summary_bar", True):
        avg_conf = sum(d.confidence for d in detections) / len(detections) if detections else 0.0
        dry_count = sum(1 for _, is_dry in classified if is_dry)
        leafy_count = len(classified) - dry_count
        tag = f" | Model: {model_name}" if model_name else ""
        summary = (
            f"Trees: {len(detections)} (Leafy: {leafy_count}, Dry: {dry_count})"
            f" | Avg conf: {avg_conf:.2f}{tag}"
        )
        bar_scale = 0.75 * scale
        bar_thick = max(2, int(round(1.8 * scale)))
        (sw, sh), _ = cv2.getTextSize(summary, font, bar_scale, bar_thick)
        pad = int(round(12 * scale))
        cv2.rectangle(canvas, (0, 0), (sw + pad * 2, sh + pad * 2), label_bg, -1)
        cv2.putText(
            canvas, summary, (pad, sh + pad), font, bar_scale, label_fg, bar_thick, cv2.LINE_AA
        )

    os.makedirs(os.path.dirname(os.path.abspath(output_path)), exist_ok=True)
    if not cv2.imwrite(output_path, canvas):
        raise PluginExecutionError(f"Failed to write detection overlay image: {output_path}")
    return output_path
