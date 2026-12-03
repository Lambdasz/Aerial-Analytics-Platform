#!/usr/bin/env python3
"""Module 8 RGB land-cover classification plugin using DeepLabV3+."""
from __future__ import annotations

import argparse
import json
import re
import sys
import time
from pathlib import Path

try:
    import yaml
except ImportError:  # pragma: no cover
    yaml = None

import numpy as np

from core.geo import parse_image_bounds_param, rasterize_geometry_mask, resolve_wgs84_georeference
from core.plots import analyze_plots, build_grid_plots, parse_plots
from core.scale import resolve_gsd
from core.vector import trace_mask_polygons

PLUGIN_DIR = Path(__file__).resolve().parent
DEFAULT_CLASSES = [
    {"id": 1, "name": "vegetation", "color": "#2E7D32"},
    {"id": 2, "name": "bare_soil", "color": "#8D6E63"},
    {"id": 3, "name": "water", "color": "#1976D2"},
    {"id": 4, "name": "built_up", "color": "#757575"},
    {"id": 5, "name": "other", "color": "#BDBDBD"},
]
BACKBONES = {"resnet101", "xception"}
SUPPORTED_MIME_TYPES = {"image/jpeg", "image/png", "image/tiff"}


def load_manifest() -> dict:
    if yaml is None:
        return {"metadata": {"id": "rgb-landcover-classification", "version": "1.0.0"}}
    try:
        parsed = yaml.safe_load((PLUGIN_DIR / "plugin.yaml").read_text(encoding="utf-8"))
        return parsed if isinstance(parsed, dict) else {"metadata": {"id": "rgb-landcover-classification", "version": "1.0.0"}}
    except (OSError, yaml.YAMLError):
        return {"metadata": {"id": "rgb-landcover-classification", "version": "1.0.0"}}


def validate_parameters(raw: dict) -> dict:
    if not isinstance(raw, dict):
        raise ValueError("parameters must be an object")
    backbone = raw.get("backbone", "resnet101")
    if backbone not in BACKBONES:
        raise ValueError("backbone must be 'resnet101' or 'xception'")
    confidence = float(raw.get("min_confidence", 0.5))
    if not 0 <= confidence <= 1:
        raise ValueError("min_confidence must be between 0 and 1")
    gsd = float(raw.get("gsd_m_per_px", 0))
    if gsd < 0:
        raise ValueError("gsd_m_per_px must be non-negative")
    tile_size = int(raw.get("tile_size", 512))
    if tile_size < 0:
        raise ValueError("tile_size must be non-negative")
    tile_overlap = int(raw.get("tile_overlap", 64))
    if tile_overlap < 0:
        raise ValueError("tile_overlap must be non-negative")
    if tile_size > 0 and tile_overlap >= tile_size:
        raise ValueError("tile_overlap must be smaller than tile_size")
    grid_rows = int(raw.get("grid_rows", 0))
    grid_cols = int(raw.get("grid_cols", 0))
    if grid_rows < 0 or grid_cols < 0:
        raise ValueError("grid_rows and grid_cols must be non-negative")
    if (grid_rows > 0) != (grid_cols > 0):
        raise ValueError("grid_rows and grid_cols must both be positive when using grid division")
    spectral_refinement = bool(raw.get("spectral_refinement", True))
    if raw.get("classes_json"):
        parse_classes(str(raw["classes_json"]))
    if raw.get("plots_json"):
        parse_plots(str(raw["plots_json"]))
    if raw.get("image_bounds"):
        parse_image_bounds_param(raw["image_bounds"])
    return {
        **raw,
        "backbone": backbone,
        "min_confidence": confidence,
        "gsd_m_per_px": gsd,
        "tile_size": tile_size,
        "tile_overlap": tile_overlap,
        "grid_rows": grid_rows,
        "grid_cols": grid_cols,
        "spectral_refinement": spectral_refinement,
    }


def parse_classes(raw: str) -> list[dict]:
    if not raw or not raw.strip():
        return list(DEFAULT_CLASSES)
    try:
        classes = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise ValueError(f"classes_json is invalid: {exc}") from exc
    if not isinstance(classes, list) or len(classes) != len(DEFAULT_CLASSES):
        raise ValueError("classes_json must contain exactly five model classes")
    if any(not isinstance(item, dict) for item in classes):
        raise ValueError("classes_json entries must be objects")
    ids = {item.get("id") for item in classes}
    names = {item.get("name") for item in classes}
    if ids != set(range(1, 6)) or len(names) != 5:
        raise ValueError("classes_json IDs must be exactly 1, 2, 3, 4, 5 with unique names")
    if any(
        not isinstance(item.get("name"), str)
        or not item["name"].strip()
        or not isinstance(item.get("color"), str)
        or not re.fullmatch(r"#[0-9A-Fa-f]{6}", item["color"])
        for item in classes
    ):
        raise ValueError("classes_json entries require a name and #RRGGBB color")
    return classes


def report_progress(job_id: str, percent: int, stage: str, stream=sys.stdout) -> None:
    event = {"job_id": job_id, "percent": max(0, min(100, int(percent))), "stage": stage}
    print(f"PROGRESS:{json.dumps(event, separators=(',', ':'))}", file=stream, flush=True)


def build_analysis_mask(aoi: dict | None, width: int, height: int, metadata: dict) -> list[list[bool]]:
    if not aoi:
        return [[True] * width for _ in range(height)]
    georeference = (metadata or {}).get("georeference") or None
    mask = rasterize_geometry_mask(aoi, width, height, georeference)
    return mask.tolist()


def calculate_metrics(
    labels: list[list[int]] | np.ndarray,
    gsd: float | None,
    analysis_mask: list[list[bool]] | np.ndarray,
    classes: list[dict] | None = None,
) -> dict:
    classes = classes or DEFAULT_CLASSES
    labels_arr = np.asarray(labels, dtype=np.int32)
    mask_arr = np.asarray(analysis_mask, dtype=bool)
    selected = labels_arr[mask_arr]
    total = int(selected.size)
    gsd_val = float(gsd) if gsd and gsd > 0 else None

    by_name = {item["name"]: item["id"] for item in classes}
    metrics: dict[str, float | int | None] = {}
    for item in DEFAULT_CLASSES:
        name = item["name"]
        cid = by_name.get(name)
        if total and cid is not None:
            count = int(np.count_nonzero(selected == cid))
            metrics[f"{name}_pct"] = round(count / total * 100.0, 4)
        else:
            metrics[f"{name}_pct"] = None

    unclassified = int(np.count_nonzero(selected == 0)) if total else 0
    metrics["unclassified_pct"] = round(unclassified / total * 100.0, 4) if total else 0.0
    metrics["total_pixels_analyzed"] = total
    metrics["gsd_m_per_px"] = gsd_val

    for item in DEFAULT_CLASSES:
        name = item["name"]
        cid = by_name.get(name)
        if cid is not None and gsd_val:
            count = int(np.count_nonzero(selected == cid))
            metrics[f"{name}_area_m2"] = round(count * gsd_val * gsd_val, 4)
        else:
            metrics[f"{name}_area_m2"] = None
    return metrics


def _polygon_area_px(rings: list[list[list[int]]]) -> float:
    def ring_area(ring: list[list[int]]) -> float:
        total = 0.0
        for i in range(len(ring) - 1):
            total += ring[i][0] * ring[i + 1][1] - ring[i + 1][0] * ring[i][1]
        return abs(total) * 0.5

    area = ring_area(rings[0])
    for hole in rings[1:]:
        area -= ring_area(hole)
    return max(0.0, area)


def build_boundary_geojson(
    labels: list[list[int]] | np.ndarray,
    classes: list[dict],
    analysis_mask: list[list[bool]] | np.ndarray,
    gsd: float | None = None,
) -> dict:
    """Trace exact pixel-coordinate class contour polygons for map/layer adapters.

    The result is explicitly pixel CRS unless transformed via `georeference_boundary`.
    """
    labels_arr = np.asarray(labels, dtype=np.int32)
    mask_arr = np.asarray(analysis_mask, dtype=bool)
    height, width = labels_arr.shape[:2]
    total_px = height * width
    # On large aerial photos, simplify staircase contours and skip tiny micro-speckles so
    # every GeoJSON feature stays compact and safely under Module 3's 64 KB per-feature limit.
    simplify_tol = max(1.5, max(width, height) / 600.0) if total_px > 100_000 else 0.0
    min_poly_area_px = max(16, int(total_px * 0.00005)) if total_px > 100_000 else 1

    gsd_val = float(gsd) if gsd and gsd > 0 else None
    features = []
    for item in classes:
        binary = (labels_arr == item["id"]) & mask_arr
        if not binary.any():
            continue
        for poly_coords in trace_mask_polygons(
            binary,
            simplify_tolerance=simplify_tol,
            max_vertices_per_polygon=400,
        ):
            area_px = _polygon_area_px(poly_coords)
            if area_px < min_poly_area_px:
                continue
            props = {
                "class_id": item["id"],
                "class_name": item["name"],
                "color": item["color"],
                "area_px": int(round(area_px)),
            }
            if gsd_val:
                props["area_m2"] = round(area_px * gsd_val * gsd_val, 4)
            features.append(
                {
                    "type": "Feature",
                    "properties": props,
                    "geometry": {
                        "type": "Polygon",
                        "coordinates": poly_coords,
                    },
                }
            )
    return {"type": "FeatureCollection", "features": features, "coordinate_system": "pixel"}


def georeference_boundary(boundary: dict, georeference: dict, width: int, height: int) -> dict:
    """Convert pixel GeoJSON to WGS84 using [min_lon, min_lat, max_lon, max_lat]."""
    bounds = georeference.get("bounds")
    crs = georeference.get("crs")
    if crs not in {"EPSG:4326", "WGS84"}:
        raise ValueError("boundary georeferencing requires WGS84/EPSG:4326 metadata")
    if not isinstance(bounds, list) or len(bounds) != 4 or width <= 0 or height <= 0:
        raise ValueError("georeferencing bounds must be [min_lon, min_lat, max_lon, max_lat]")
    min_lon, min_lat, max_lon, max_lat = (float(value) for value in bounds)

    def transform(point: list[float]) -> list[float]:
        x, y = point
        return [
            round(min_lon + (x / width) * (max_lon - min_lon), 6),
            round(max_lat - (y / height) * (max_lat - min_lat), 6),
        ]

    transformed = json.loads(json.dumps(boundary))
    for feature in transformed["features"]:
        for ring in feature["geometry"]["coordinates"]:
            for index, point in enumerate(ring):
                ring[index] = transform(point)
    transformed["coordinate_system"] = "WGS84"
    transformed["crs"] = "EPSG:4326"
    return transformed


def healthcheck() -> int:
    manifest = load_manifest()
    model_spec = json.loads((PLUGIN_DIR / "model.json").read_text(encoding="utf-8"))
    details = {"model_family": model_spec["family"], "supported_backbones": model_spec["supported_backbones"]}
    missing = []
    for module in ("yaml", "torch", "torchvision", "PIL"):
        try:
            __import__(module)
        except ImportError:
            missing.append(module)
    details["dependencies_ready"] = not missing
    details["missing_dependencies"] = missing
    info = {
        "status": "healthy" if not missing else "unhealthy",
        "plugin_id": manifest["metadata"]["id"],
        "version": manifest["metadata"]["version"],
        "details": details,
        "error": None if not missing else "Missing dependencies: " + ", ".join(missing),
    }
    print(json.dumps(info))
    return 0 if not missing else 1


def _dump_yaml(data: dict) -> str:
    if yaml is not None:
        return yaml.safe_dump(data, sort_keys=False, allow_unicode=True)
    err = json.dumps(str(data.get("error", "")))
    return (
        f'execution_id: "{data.get("execution_id", "unknown")}"\n'
        f'status: "{data.get("status", "failure")}"\n'
        f"execution_time_ms: {int(data.get('execution_time_ms', 0))}\n"
        "metrics: {}\n"
        "artifacts: {}\n"
        f"error: {err}\n"
    )


def _write_failure(path: Path, execution_id: str, message: str) -> int:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        _dump_yaml(
            {
                "execution_id": execution_id,
                "status": "failure",
                "execution_time_ms": 0,
                "metrics": {},
                "artifacts": {},
                "error": message,
            }
        ),
        encoding="utf-8",
    )
    print(message, file=sys.stderr)
    return 1


def _render_rgba_mask(labels_arr: np.ndarray, classes: list[dict]) -> np.ndarray:
    lut = np.zeros((256, 4), dtype=np.uint8)
    for item in classes:
        lut[item["id"]] = tuple(bytes.fromhex(item["color"][1:])) + (255,)
    return lut[labels_arr.astype(np.uint8)]


def run(input_path: Path, output_path: Path) -> int:
    started = time.perf_counter()
    try:
        if yaml is None:
            raise ImportError("PyYAML package is not installed")
        payload = yaml.safe_load(input_path.read_text(encoding="utf-8"))
        if not isinstance(payload, dict):
            raise ValueError("Input YAML payload must be a mapping")
        execution_id = str(payload.get("execution_id", "unknown"))
        report_progress(execution_id, 5, "validating_input")
        target = payload["target"]
        image_path = Path(target["image_path"])
        params = validate_parameters(payload.get("parameters", {}))
        classes = parse_classes(params.get("classes_json", ""))
        plots = parse_plots(params.get("plots_json", ""))
        if target["mime_type"] not in SUPPORTED_MIME_TYPES:
            raise ValueError("unsupported image MIME type")
        if not image_path.is_file():
            raise FileNotFoundError(f"image not found: {image_path}")

        from PIL import Image
        import torch
        from core.classify import (
            apply_spectral_refinement,
            extract_checkpoint_preprocessing,
            load_checkpoint_state_dict,
            predict_tiled_probabilities,
            smooth_label_mask,
        )
        from model import build_model

        raw_image = Image.open(image_path)
        has_alpha = raw_image.mode in {"RGBA", "LA"} or "transparency" in raw_image.info
        valid_alpha_mask = (
            np.array(raw_image.convert("RGBA"), dtype=np.uint8)[:, :, 3] > 0
            if has_alpha
            else None
        )
        image = raw_image.convert("RGB")
        width, height = image.size
        rgb_np = np.array(image, dtype=np.uint8)
        report_progress(execution_id, 15, "loading_model")
        model = build_model(params["backbone"], len(classes))
        weights = Path(params.get("weights_path", f"models/deeplabv3plus_{params['backbone']}.pt"))
        if not weights.is_absolute():
            weights = PLUGIN_DIR / weights
        if not weights.is_file():
            raise FileNotFoundError(f"trained weights not found: {weights}")
        checkpoint = torch.load(weights, map_location="cpu", weights_only=True)
        model.load_state_dict(load_checkpoint_state_dict(checkpoint))
        prep = extract_checkpoint_preprocessing(checkpoint)
        eff_tile_size = params["tile_size"] if params["tile_size"] > 0 else prep["input_size"]
        eff_tile_overlap = params["tile_overlap"]

        report_progress(execution_id, 45, "classifying")
        probabilities, tiles_processed = predict_tiled_probabilities(
            model,
            rgb_np,
            tile_size=eff_tile_size,
            tile_overlap=eff_tile_overlap,
            preprocessing=prep,
        )
        if params["spectral_refinement"]:
            probabilities = apply_spectral_refinement(probabilities, rgb_np, classes)
        conf_arr = probabilities.max(axis=0).astype(np.float32)
        labels_arr = (probabilities.argmax(axis=0) + 1).astype(np.uint8)
        labels_arr[conf_arr < params["min_confidence"]] = 0
        if params["spectral_refinement"]:
            labels_arr = smooth_label_mask(labels_arr, len(classes))

        metadata = dict(target.get("metadata") or {})
        metadata.setdefault("resolution", [width, height])
        georeference = (
            resolve_wgs84_georeference(
                metadata,
                params.get("gsd_m_per_px") or None,
                width,
                height,
                image_bounds_param=params.get("image_bounds"),
                image_path=str(image_path),
            )
            or {}
        )
        if georeference and "georeference" not in metadata:
            metadata["georeference"] = georeference
        scale_info = resolve_gsd(params, metadata, str(image_path))
        effective_gsd = scale_info.gsd_m_per_px

        aoi = payload.get("aoi")
        if aoi:
            analysis_mask = rasterize_geometry_mask(aoi, width, height, georeference or None)
        else:
            analysis_mask = np.ones((height, width), dtype=bool)
        if valid_alpha_mask is not None:
            analysis_mask = analysis_mask & valid_alpha_mask
        labels_arr = np.where(analysis_mask, labels_arr, 0).astype(np.uint8)

        out_dir = Path(payload.get("output_dir") or output_path.parent)
        out_dir.mkdir(parents=True, exist_ok=True)
        mask_path = out_dir / "mask.png"
        Image.fromarray(_render_rgba_mask(labels_arr, classes), mode="RGBA").save(mask_path)

        report_progress(execution_id, 80, "computing_statistics")
        metrics = calculate_metrics(labels_arr, effective_gsd, analysis_mask, classes)
        selected_count = metrics["total_pixels_analyzed"]
        per_class = []
        for item in classes:
            cls_mask = (labels_arr == item["id"]) & analysis_mask
            pixels = int(cls_mask.sum())
            per_class.append(
                {
                    **item,
                    "pixels": pixels,
                    "percent": round(pixels / selected_count * 100.0, 4) if selected_count else 0.0,
                    "area_m2": round(pixels * effective_gsd ** 2, 4) if effective_gsd else None,
                    "mean_confidence": round(float(conf_arr[cls_mask].mean()), 4) if pixels > 0 else None,
                }
            )

        if not plots and params["grid_rows"] > 0 and params["grid_cols"] > 0:
            plots = build_grid_plots(
                width,
                height,
                params["grid_rows"],
                params["grid_cols"],
                georeference or None,
            )

        plot_analysis = None
        plot_analysis_path = None
        if plots:
            report_progress(execution_id, 88, "analyzing_plots")
            plot_analysis = analyze_plots(
                labels_arr,
                conf_arr,
                analysis_mask,
                plots,
                classes,
                effective_gsd,
                width,
                height,
                georeference or None,
            )
            plot_analysis_path = out_dir / "plot_analysis.json"
            plot_analysis_path.write_text(json.dumps(plot_analysis, indent=2), encoding="utf-8")

        stats = {
            "backbone": params["backbone"],
            "model_family": "DeepLabV3+",
            "inference": {
                "tile_size": eff_tile_size,
                "tile_overlap": eff_tile_overlap,
                "tiles_processed": tiles_processed,
                "normalization_applied": prep["mean"] is not None,
                "spectral_refinement": params["spectral_refinement"],
                "alpha_nodata_excluded": valid_alpha_mask is not None,
            },
            "scale": {
                "gsd_m_per_px": scale_info.gsd_m_per_px,
                "source": scale_info.source,
                "confidence": scale_info.confidence,
            },
            "classes": per_class,
            "metrics": metrics,
        }
        if plot_analysis is not None:
            stats["plot_analysis"] = plot_analysis

        stats_path = out_dir / "class_statistics.json"
        stats_path.write_text(json.dumps(stats, indent=2), encoding="utf-8")

        report_progress(execution_id, 92, "vectorizing_boundaries")
        boundary_path = None
        if georeference:
            boundary = build_boundary_geojson(labels_arr, classes, analysis_mask, effective_gsd)
            boundary = georeference_boundary(boundary, georeference, width, height)
            boundary_path = out_dir / "boundary.geojson"
            boundary_path.write_text(json.dumps(boundary, indent=2), encoding="utf-8")

        elapsed = int((time.perf_counter() - started) * 1000)
        report_progress(execution_id, 100, "writing_output")

        mask_artifact: dict = {"file_path": str(mask_path.resolve()), "format": "image/png"}
        if georeference.get("crs") in {"EPSG:4326", "WGS84"} and georeference.get("bounds"):
            mask_artifact["bounds"] = georeference["bounds"]
        artifacts = {
            "mask_raster": mask_artifact,
            "class_statistics": {"file_path": str(stats_path.resolve()), "format": "application/json"},
        }
        if boundary_path is not None:
            artifacts["boundary_vector"] = {
                "file_path": str(boundary_path.resolve()),
                "format": "application/geo+json",
            }
        if plot_analysis_path is not None:
            artifacts["plot_analysis"] = {
                "file_path": str(plot_analysis_path.resolve()),
                "format": "application/json",
            }

        result = {
            "execution_id": execution_id,
            "status": "success",
            "execution_time_ms": elapsed,
            "metrics": metrics,
            "artifacts": artifacts,
            "error": None,
        }
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_text(_dump_yaml(result), encoding="utf-8")
        return 0
    except Exception as exc:
        return _write_failure(output_path, locals().get("execution_id", "unknown"), f"{type(exc).__name__}: {exc}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--healthcheck", action="store_true")
    parser.add_argument("--validate-parameters")
    parser.add_argument("--input")
    parser.add_argument("--output")
    args = parser.parse_args()
    if args.healthcheck:
        return healthcheck()
    if args.validate_parameters:
        try:
            validate_parameters(json.loads(args.validate_parameters))
            print("valid")
            return 0
        except (ValueError, json.JSONDecodeError) as exc:
            print(str(exc), file=sys.stderr)
            return 2
    if args.input and args.output:
        return run(Path(args.input), Path(args.output))
    parser.error("provide --healthcheck or --input and --output")


if __name__ == "__main__":
    raise SystemExit(main())
