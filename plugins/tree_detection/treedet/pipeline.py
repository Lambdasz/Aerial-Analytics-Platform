"""Glue between the platform payload and the Module 7 features.

``parse_payload`` and ``analyze`` are pure; ``main.py`` does the I/O around them:

    payload.yaml --parse_payload--> RunRequest --detect_trees--> DetectionOutput
                 --analyze--> PluginOutput --to_execution_result--> result.yaml
"""

import os
from collections.abc import Mapping
from datetime import datetime
from typing import Any

from pydantic import BaseModel, ConfigDict, Field

from .area import count_trees_in_area, parse_polygons, point_in_polygons, polygon_area_m2
from .counting import count_trees
from .density import calculate_tree_density
from .errors import PluginExecutionError
from .filtering import filter_by_confidence
from .location import locate_detections, to_location_output
from .models import (
    DensityUnit,
    DetectionInput,
    DetectionOutput,
    GeoCoordinate,
    ImageGeoreference,
    PluginOutput,
)
from .output import build_plugin_output


class RunParameters(BaseModel):
    """User parameters from plugin.yaml (unknown keys are ignored)."""

    model_config = ConfigDict(frozen=True, extra="ignore")

    confidence_threshold: float = Field(default=0.20, ge=0.0, le=1.0)
    density_unit: DensityUnit = "per_ha"
    detector: str = "deepforest"
    model_path: str = ""
    iou_threshold: float = Field(default=0.35, ge=0.0, le=1.0)
    gsd_cm: float = Field(default=2.0, gt=0.0)


class RunRequest(BaseModel):
    model_config = ConfigDict(frozen=True)

    execution_id: str
    detection_input: DetectionInput
    parameters: RunParameters
    georef: ImageGeoreference
    aoi: dict[str, Any] | None = None


def aoi_geometry_of(aoi: Mapping[str, Any] | None) -> Mapping[str, Any] | None:
    """Extract GeoJSON geometry from either ``{type, geometry}`` wrapper or raw GeoJSON."""
    if not aoi:
        return None
    return aoi["geometry"] if "geometry" in aoi else aoi


DEFAULT_FOCAL_35MM = 24.0
FULL_FRAME_WIDTH_MM = 36.0
MAX_AGL_ALTITUDE_M = 400.0
GSD_M_BOUNDS = (0.005, 0.50)


def resolve_gsd_m(metadata: Mapping[str, Any], width_px: int, fallback_gsd_cm: float) -> float:
    """Resolve ground sampling distance (m/px) from explicit gsd_m, drone altitude, or fallback."""
    explicit = metadata.get("gsd_m")
    if explicit is not None and float(explicit) > 0:
        return float(explicit)

    raw_alt = metadata.get("relative_altitude")
    if raw_alt is None:
        raw_alt = metadata.get("altitude")
    if raw_alt is not None and width_px > 0:
        alt_m = float(raw_alt)
        # Ignore values above typical drone AGL ceiling (likely GPS ASL altitude).
        if 0.0 < alt_m <= MAX_AGL_ALTITUDE_M:
            sensor_mm = metadata.get("sensor_width_mm")
            focal_mm = metadata.get("focal_length_mm")
            if sensor_mm and focal_mm and float(focal_mm) > 0:
                ratio = float(sensor_mm) / float(focal_mm)
            else:
                focal_35 = float(metadata.get("focal_length_35mm") or DEFAULT_FOCAL_35MM)
                ratio = FULL_FRAME_WIDTH_MM / focal_35
            low, high = GSD_M_BOUNDS
            return min(high, max(low, (alt_m * ratio) / width_px))

    return fallback_gsd_cm / 100.0


def parse_payload(payload: Mapping[str, Any]) -> RunRequest:
    """Validate an execution payload and pull out what Module 7 needs."""
    if not isinstance(payload, Mapping):
        raise PluginExecutionError("Execution payload must be a YAML/JSON mapping")

    target = payload.get("target")
    if not isinstance(target, Mapping):
        raise PluginExecutionError("Execution payload must contain a 'target' mapping")

    metadata = target.get("metadata") or {}
    if not isinstance(metadata, Mapping):
        raise PluginExecutionError("Target 'metadata' must be a mapping")

    raw_params = payload.get("parameters") or {}
    if not isinstance(raw_params, Mapping):
        raise PluginExecutionError("Payload 'parameters' must be a mapping")
    parameters = RunParameters.model_validate(raw_params)

    gps = metadata.get("gps")
    resolution = metadata.get("resolution")
    if not isinstance(gps, Mapping) or "lat" not in gps or "lon" not in gps:
        raise PluginExecutionError("Image metadata must contain 'gps' with 'lat' and 'lon'")
    if not isinstance(resolution, (list, tuple)) or len(resolution) < 2:
        raise PluginExecutionError("Image metadata must contain 'resolution' as [width, height]")

    aoi = payload.get("aoi")
    geometry = aoi_geometry_of(aoi)
    if geometry is not None:
        parse_polygons(geometry)  # fail early on an invalid AOI

    try:
        width_px, height_px = int(resolution[0]), int(resolution[1])
        lat, lon = float(gps["lat"]), float(gps["lon"])
        rotation_deg = float(metadata.get("rotation_deg", 0.0))
    except (TypeError, ValueError) as exc:
        raise PluginExecutionError(f"Invalid numeric image metadata: {exc}") from exc

    if width_px <= 0 or height_px <= 0:
        raise PluginExecutionError(f"Image resolution must be positive, got [{width_px}, {height_px}]")

    image_path = str(target.get("image_path") or "").strip()
    if not image_path:
        raise PluginExecutionError("Target must contain a non-empty 'image_path'")

    image_id = str(metadata.get("image_id") or os.path.splitext(os.path.basename(image_path))[0])
    georef = ImageGeoreference(
        center=GeoCoordinate(latitude=lat, longitude=lon),
        gsd_m=resolve_gsd_m(metadata, width_px, parameters.gsd_cm),
        width_px=width_px,
        height_px=height_px,
        rotation_deg=rotation_deg,
    )

    return RunRequest(
        execution_id=str(payload.get("execution_id", "exec_unknown")),
        detection_input=DetectionInput(
            image_path=image_path,
            image_id=image_id,
            project_id=str(payload.get("session_id") or "unknown"),
            metadata=dict(metadata),
        ),
        parameters=parameters,
        georef=georef,
        aoi=aoi,
    )


def model_config_of(parameters: RunParameters, gsd_m: float | None = None) -> dict[str, Any]:
    """Build ``model_config`` for ``detect_trees``; metadata ``gsd_m`` overrides fallback ``gsd_cm``."""
    return {
        "detector": parameters.detector,
        "gsd_cm": gsd_m * 100.0 if gsd_m is not None else parameters.gsd_cm,
        "iou_threshold": parameters.iou_threshold,
        "model_path": parameters.model_path,
    }


def analyze(
    request: RunRequest,
    detection: DetectionOutput,
    counted_at: datetime,
    plugin_version: str,
) -> PluginOutput:
    """Run Features 2-6 and 8 on detector output. Pure."""
    params = request.parameters
    filtered = filter_by_confidence(detection.detections, params.confidence_threshold)
    located = locate_detections(filtered.kept, request.georef)

    geometry = aoi_geometry_of(request.aoi)
    if geometry is not None:
        boundary = {"type": "Feature", "properties": {"plot_id": "aoi"}, "geometry": geometry}
        polygons = parse_polygons(geometry)
        counted = tuple(
            d
            for d in located
            if d.center and point_in_polygons((d.center.longitude, d.center.latitude), polygons)
        )
        area_count = count_trees_in_area([d.center for d in located if d.center], boundary)
        area_m2 = polygon_area_m2(geometry)
    else:
        counted = located
        area_count = None
        g = request.georef
        area_m2 = g.width_px * g.height_px * g.gsd_m**2

    warnings = (
        ["'stub' detector used: results are placeholders, not real detections"]
        if detection.model_name == "stub"
        else []
    )
    run_metadata = {
        "plugin_version": plugin_version,
        "model_name": detection.model_name,
        "model_version": None,
        "executed_at": counted_at.isoformat(),
        "device": "cpu",
        "image_id": request.detection_input.image_id,
        "project_id": request.detection_input.project_id,
        "processing_time_s": detection.processing_time_s,
        "warnings": warnings,
    }

    return build_plugin_output(
        detections=counted,
        count=count_trees(counted, request.detection_input.image_id, counted_at),
        density=calculate_tree_density(len(counted), area_m2, params.density_unit),
        locations=to_location_output(counted),
        run_metadata=run_metadata,
        filtered=filtered,
        area_count=area_count,
    )
