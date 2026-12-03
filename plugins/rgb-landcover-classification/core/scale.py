from __future__ import annotations

import math

from .models import ScaleInfo


def gsd_from_optics(
    altitude_m: float,
    sensor_width_mm: float,
    focal_length_mm: float,
    image_width_px: float,
) -> float:
    return (altitude_m * sensor_width_mm) / (focal_length_mm * image_width_px)


def _get_field(metadata, key: str, default=None):
    if metadata is None:
        return default
    if isinstance(metadata, dict):
        return metadata.get(key, default)
    return getattr(metadata, key, default)


def resolve_gsd(parameters: dict, metadata, image_path: str) -> ScaleInfo:
    """Resolve Ground Sampling Distance (m/px) by priority:
    1. Explicit `gsd_m_per_px` parameter (> 0)
    2. WGS84 `metadata.georeference.bounds` + `resolution`
    3. Optical metadata (`altitude`, `sensor_width_mm`, `focal_length_mm`, `resolution`)
    4. None (unknown scale)
    """
    explicit = float((parameters or {}).get("gsd_m_per_px") or 0)
    if explicit > 0:
        return ScaleInfo(explicit, "explicit_parameter", "measured")

    resolution = _get_field(metadata, "resolution")
    georef = _get_field(metadata, "georeference") or {}
    if (
        isinstance(georef, dict)
        and georef.get("crs") in {None, "EPSG:4326", "WGS84"}
        and isinstance(georef.get("bounds"), list)
        and len(georef["bounds"]) == 4
        and resolution
        and len(resolution) >= 2
    ):
        width, height = float(resolution[0]), float(resolution[1])
        if width > 0 and height > 0:
            min_lon, min_lat, max_lon, max_lat = (float(v) for v in georef["bounds"])
            lon_span = abs(max_lon - min_lon)
            lat_span = abs(max_lat - min_lat)
            lat = (min_lat + max_lat) / 2.0
            gsd = (
                (lon_span * 111320.0 * math.cos(math.radians(lat)) / width)
                + (lat_span * 110540.0 / height)
            ) / 2.0
            if gsd > 0:
                return ScaleInfo(round(gsd, 6), "raster_crs", "estimated")

    altitude = _get_field(metadata, "altitude") or _get_field(metadata, "relative_altitude")
    sensor_w = _get_field(metadata, "sensor_width_mm")
    focal_l = _get_field(metadata, "focal_length_mm")
    if altitude and sensor_w and focal_l and resolution and float(resolution[0]) > 0:
        gsd = gsd_from_optics(float(altitude), float(sensor_w), float(focal_l), float(resolution[0]))
        if gsd > 0:
            return ScaleInfo(round(gsd, 6), "optics_metadata", "estimated")

    # Fallback: estimate GSD from altitude using platform's assumed 60 deg HFOV
    # (matches Module 3 `photoFootprint.ts` so overlays align with Flight Photos)
    if altitude and float(altitude) > 0 and resolution and float(resolution[0]) > 0:
        hfov_deg = float((parameters or {}).get("hfov_deg") or 60.0)
        ground_width_m = 2.0 * float(altitude) * math.tan(math.radians(hfov_deg / 2.0))
        gsd = ground_width_m / float(resolution[0])
        if gsd > 0:
            return ScaleInfo(round(gsd, 6), "altitude_hfov", "estimated")

    return ScaleInfo()
