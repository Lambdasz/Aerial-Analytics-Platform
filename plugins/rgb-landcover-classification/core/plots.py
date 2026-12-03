"""Plot-based land-cover composition and comparison analysis."""
from __future__ import annotations

import json

import numpy as np

from .geo import rasterize_geometry_mask


def parse_plots(raw: str) -> list[dict]:
    """Parse `plots_json` parameter into a normalized list of plot dicts.

    Accepts either:
      1. A GeoJSON FeatureCollection where each Feature has a Polygon/MultiPolygon
         geometry and optional `id` / `properties.id` / `properties.name`.
      2. A JSON array of objects: `[{"id": "plot_1", "name": "Plot 1", "geometry": {...}}]`.
    """
    if not raw or not raw.strip():
        return []
    try:
        parsed = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise ValueError(f"plots_json is invalid: {exc}") from exc

    if isinstance(parsed, dict) and parsed.get("type") == "FeatureCollection":
        raw_items = parsed.get("features")
        if not isinstance(raw_items, list):
            raise ValueError("plots_json FeatureCollection must contain a 'features' list")
    elif isinstance(parsed, list):
        raw_items = parsed
    else:
        raise ValueError("plots_json must be a GeoJSON FeatureCollection or a list of plot objects")

    plots: list[dict] = []
    seen_ids: set[str] = set()
    for idx, item in enumerate(raw_items, start=1):
        if not isinstance(item, dict):
            raise ValueError("each plot entry in plots_json must be an object")
        props = item.get("properties") if isinstance(item.get("properties"), dict) else {}
        plot_id = str(item.get("id") or props.get("id") or props.get("plot_id") or f"plot_{idx}")
        plot_name = str(item.get("name") or props.get("name") or props.get("label") or plot_id)
        geometry = item.get("geometry")
        if not isinstance(geometry, dict) or geometry.get("type") not in {"Polygon", "MultiPolygon"}:
            raise ValueError(f"plot '{plot_id}' requires a GeoJSON Polygon or MultiPolygon geometry")
        if plot_id in seen_ids:
            raise ValueError(f"duplicate plot id in plots_json: '{plot_id}'")
        seen_ids.add(plot_id)
        plots.append({"plot_id": plot_id, "plot_name": plot_name, "geometry": geometry})

    return plots


def build_grid_plots(
    width: int,
    height: int,
    grid_rows: int,
    grid_cols: int,
    georeference: dict | None = None,
) -> list[dict]:
    """Divide the image into an evenly spaced grid of sub-area plots.

    Returns plot definitions compatible with `analyze_plots(...)`, using WGS84
    coordinates when `georeference` bounds are provided or pixel coordinates otherwise.
    """
    if grid_rows <= 0 or grid_cols <= 0:
        return []
    use_geo = bool(
        georeference
        and georeference.get("crs") in {"EPSG:4326", "WGS84"}
        and isinstance(georeference.get("bounds"), list)
        and len(georeference["bounds"]) == 4
    )
    if use_geo:
        min_lon, min_lat, max_lon, max_lat = (float(v) for v in georeference["bounds"])
        lon_step = (max_lon - min_lon) / grid_cols
        lat_step = (max_lat - min_lat) / grid_rows
    else:
        col_step = width / grid_cols
        row_step = height / grid_rows

    plots: list[dict] = []
    for r in range(grid_rows):
        for c in range(grid_cols):
            if use_geo:
                x0 = min_lon + c * lon_step
                x1 = min_lon + (c + 1) * lon_step
                y_top = max_lat - r * lat_step
                y_bot = max_lat - (r + 1) * lat_step
                ring = [[x0, y_top], [x1, y_top], [x1, y_bot], [x0, y_bot], [x0, y_top]]
            else:
                x0 = c * col_step
                x1 = (c + 1) * col_step
                y0 = r * row_step
                y1 = (r + 1) * row_step
                ring = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
            plot_id = f"grid_r{r + 1}_c{c + 1}"
            plots.append(
                {
                    "plot_id": plot_id,
                    "plot_name": f"Grid R{r + 1}C{c + 1}",
                    "geometry": {"type": "Polygon", "coordinates": [ring]},
                }
            )
    return plots


def analyze_plots(
    labels: np.ndarray,
    confidence: np.ndarray | None,
    analysis_mask: np.ndarray,
    plots: list[dict],
    classes: list[dict],
    gsd_m_per_px: float | None,
    width: int,
    height: int,
    georeference: dict | None = None,
) -> dict:
    """Compute land-cover composition per plot and cross-plot comparison metrics."""
    labels_arr = np.asarray(labels, dtype=np.int32)
    mask_arr = np.asarray(analysis_mask, dtype=bool)
    conf_arr = np.asarray(confidence, dtype=np.float32) if confidence is not None else None
    gsd = float(gsd_m_per_px) if gsd_m_per_px and gsd_m_per_px > 0 else None

    plot_results: list[dict] = []
    for plot in plots:
        plot_mask = rasterize_geometry_mask(plot["geometry"], width, height, georeference) & mask_arr
        total_pixels = int(plot_mask.sum())
        unclassified_pixels = int(((labels_arr == 0) & plot_mask).sum()) if total_pixels else 0

        per_class: list[dict] = []
        dominant_class = None
        dominant_pixels = 0
        for item in classes:
            cls_mask = (labels_arr == item["id"]) & plot_mask
            pixels = int(cls_mask.sum())
            pct = round(pixels / total_pixels * 100.0, 4) if total_pixels else 0.0
            area_m2 = round(pixels * gsd * gsd, 4) if gsd else None
            mean_conf = (
                round(float(conf_arr[cls_mask].mean()), 4)
                if conf_arr is not None and pixels > 0
                else None
            )
            if pixels > dominant_pixels:
                dominant_pixels = pixels
                dominant_class = item["name"]
            per_class.append(
                {
                    "id": item["id"],
                    "name": item["name"],
                    "color": item["color"],
                    "pixels": pixels,
                    "percent": pct,
                    "area_m2": area_m2,
                    "mean_confidence": mean_conf,
                }
            )

        plot_results.append(
            {
                "plot_id": plot["plot_id"],
                "plot_name": plot["plot_name"],
                "total_pixels": total_pixels,
                "total_area_m2": round(total_pixels * gsd * gsd, 4) if gsd else None,
                "unclassified_pct": (
                    round(unclassified_pixels / total_pixels * 100.0, 4) if total_pixels else 0.0
                ),
                "dominant_class": dominant_class,
                "classes": per_class,
            }
        )

    # Cross-plot comparison summary
    by_class: dict[str, dict] = {}
    rankings: dict[str, list[dict]] = {}
    for item in classes:
        cls_name = item["name"]
        entries = []
        for pr in plot_results:
            cls_entry = next(c for c in pr["classes"] if c["name"] == cls_name)
            entries.append(
                {
                    "plot_id": pr["plot_id"],
                    "plot_name": pr["plot_name"],
                    "percent": cls_entry["percent"],
                    "area_m2": cls_entry["area_m2"],
                }
            )
        ordered = sorted(entries, key=lambda e: (-e["percent"], e["plot_id"]))
        rankings[cls_name] = ordered
        pcts = [e["percent"] for e in entries]
        if pcts:
            min_pct = min(pcts)
            max_pct = max(pcts)
            mean_pct = round(sum(pcts) / len(pcts), 4)
            by_class[cls_name] = {
                "min_pct": min_pct,
                "max_pct": max_pct,
                "mean_pct": mean_pct,
                "range_pct": round(max_pct - min_pct, 4),
                "highest_plot": ordered[0]["plot_id"],
                "lowest_plot": ordered[-1]["plot_id"],
            }

    return {
        "plot_count": len(plot_results),
        "coordinate_system": "WGS84" if (georeference and georeference.get("bounds")) else "pixel",
        "gsd_m_per_px": gsd,
        "plots": plot_results,
        "comparison": {
            "by_class": by_class,
            "rankings": rankings,
        },
    }
