from __future__ import annotations

import math

import numpy as np

from .models import PluginExecutionError


def parse_image_bounds_param(raw: str | list | None) -> list[float] | None:
    """Parse optional `image_bounds` parameter ('min_lon,min_lat,max_lon,max_lat' or JSON array)."""
    if raw is None:
        return None
    if isinstance(raw, list):
        vals = raw
    elif isinstance(raw, str):
        text = raw.strip()
        if not text:
            return None
        if text.startswith("["):
            import json
            vals = json.loads(text)
        else:
            vals = [part.strip() for part in text.split(",")]
    else:
        raise ValueError("image_bounds must be 'min_lon,min_lat,max_lon,max_lat' or a 4-number JSON array")
    if not isinstance(vals, list) or len(vals) != 4:
        raise ValueError("image_bounds must contain exactly 4 numbers: [min_lon, min_lat, max_lon, max_lat]")
    b = [float(v) for v in vals]
    if not (-180.0 <= b[0] < b[2] <= 180.0 and -90.0 <= b[1] < b[3] <= 90.0):
        raise ValueError("image_bounds must be valid WGS84 [min_lon, min_lat, max_lon, max_lat]")
    return b


def read_exif_gps(image_path: str | None) -> dict | None:
    """Read WGS84 GPS {lat, lon, altitude?} from JPEG/TIFF EXIF if available."""
    if not image_path:
        return None
    try:
        from PIL import Image

        with Image.open(image_path) as im:
            exif = im.getexif()
            if not exif:
                return None
            gps_ifd = exif.get_ifd(34853)  # GPSInfo tag
            if not gps_ifd:
                return None

            def _dms_to_deg(dms, ref: str) -> float:
                deg = float(dms[0]) + float(dms[1]) / 60.0 + float(dms[2]) / 3600.0
                return -deg if str(ref).upper() in {"S", "W"} else deg

            if 2 in gps_ifd and 4 in gps_ifd:
                lat = _dms_to_deg(gps_ifd[2], gps_ifd.get(1, "N"))
                lon = _dms_to_deg(gps_ifd[4], gps_ifd.get(3, "E"))
                if -90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0:
                    result = {"lat": lat, "lon": lon}
                    if 6 in gps_ifd:
                        result["altitude"] = float(gps_ifd[6])
                    return result
    except Exception:
        return None
    return None


def resolve_wgs84_georeference(
    metadata: dict | None,
    gsd_m_per_px: float | None,
    width: int,
    height: int,
    image_bounds_param: str | list | None = None,
    image_path: str | None = None,
) -> dict | None:
    """Resolve WGS84 bounds `{crs: 'EPSG:4326', bounds: [min_lon, min_lat, max_lon, max_lat]}`.

    Priority:
      1. Explicit `image_bounds` parameter override
      2. Explicit `metadata.georeference` with WGS84/EPSG:4326 bounds
      3. `metadata.gps` (`{lat, lon}`) or EXIF GPS from `image_path` + GSD/altitude footprint
    Returns `None` when no valid WGS84 georeference can be determined.
    """
    override = parse_image_bounds_param(image_bounds_param)
    if override is not None:
        return {"crs": "EPSG:4326", "bounds": override}

    meta = metadata or {}
    georef = meta.get("georeference")
    if (
        isinstance(georef, dict)
        and georef.get("crs") in {"EPSG:4326", "WGS84"}
        and isinstance(georef.get("bounds"), list)
        and len(georef["bounds"]) == 4
    ):
        b = [float(v) for v in georef["bounds"]]
        if -180.0 <= b[0] < b[2] <= 180.0 and -90.0 <= b[1] < b[3] <= 90.0:
            return {"crs": "EPSG:4326", "bounds": b}

    gps = meta.get("gps")
    if not (isinstance(gps, dict) and "lat" in gps and "lon" in gps):
        gps = read_exif_gps(image_path)
    if isinstance(gps, dict) and "lat" in gps and "lon" in gps and width > 0 and height > 0:
        lat = float(gps["lat"])
        lon = float(gps["lon"])
        if -90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0:
            gsd = float(gsd_m_per_px) if gsd_m_per_px and gsd_m_per_px > 0 else None
            if gsd is None:
                alt = meta.get("altitude") or meta.get("relative_altitude") or gps.get("altitude")
                if alt and float(alt) > 0:
                    gsd = (2.0 * float(alt) * math.tan(math.radians(60.0 / 2.0))) / width
                else:
                    gsd = 0.05
            half_w_m = (width * gsd) / 2.0
            half_h_m = (height * gsd) / 2.0
            d_lat = half_h_m / 111320.0
            cos_lat = max(math.cos(math.radians(lat)), 1e-6)
            d_lon = half_w_m / (111320.0 * cos_lat)
            bounds = [
                round(max(-180.0, lon - d_lon), 9),
                round(max(-90.0, lat - d_lat), 9),
                round(min(180.0, lon + d_lon), 9),
                round(min(90.0, lat + d_lat), 9),
            ]
            if bounds[2] > bounds[0] and bounds[3] > bounds[1]:
                return {"crs": "EPSG:4326", "bounds": bounds}
    return None


def read_wgs84_georef(image_path: str):
    try:
        import rasterio
        from rasterio.warp import transform_bounds
    except ImportError:
        return None
    try:
        with rasterio.open(image_path) as source:
            if source.crs is None or source.transform.is_identity:
                return None
            bounds = source.bounds
            if source.crs.to_epsg() != 4326:
                bounds = transform_bounds(source.crs, "EPSG:4326", *bounds)
            return {"transform": source.transform, "bounds": list(bounds), "crs": "EPSG:4326"}
    except Exception:
        return None


def aoi_pixel_mask(aoi_geometry: dict, transform, shape: tuple[int, int]):
    try:
        from rasterio.features import geometry_mask

        if aoi_geometry.get("type") not in {"Polygon", "MultiPolygon"}:
            raise PluginExecutionError("AOI must be Polygon or MultiPolygon")
        mask = geometry_mask([aoi_geometry], out_shape=shape, transform=transform, invert=True)
        if not mask.any():
            raise PluginExecutionError("AOI does not intersect image")
        return mask
    except ImportError as exc:
        raise PluginExecutionError("AOI requires rasterio") from exc


def assert_lon_lat(coords):
    def walk(value):
        if (
            isinstance(value, list)
            and len(value) >= 2
            and all(isinstance(x, (int, float)) for x in value[:2])
        ):
            if not (-180 <= value[0] <= 180 and -90 <= value[1] <= 90):
                raise PluginExecutionError("coordinates must be [longitude, latitude]")
        elif isinstance(value, list):
            for child in value:
                walk(child)

    walk(coords)


def _wgs84_ring_to_pixel(
    ring: list[list[float]],
    georeference: dict,
    width: int,
    height: int,
) -> list[list[float]]:
    bounds = georeference.get("bounds")
    crs = georeference.get("crs")
    if crs not in {"EPSG:4326", "WGS84"}:
        raise ValueError("georeferenced AOI/plot requires WGS84/EPSG:4326 metadata")
    if not isinstance(bounds, list) or len(bounds) != 4 or width <= 0 or height <= 0:
        raise ValueError("georeferencing bounds must be [min_lon, min_lat, max_lon, max_lat]")
    min_lon, min_lat, max_lon, max_lat = (float(v) for v in bounds)
    lon_span = max_lon - min_lon
    lat_span = max_lat - min_lat
    if lon_span <= 0 or lat_span <= 0:
        raise ValueError("georeferencing bounds must have positive width and height")
    return [
        [
            (float(pt[0]) - min_lon) / lon_span * width,
            (max_lat - float(pt[1])) / lat_span * height,
        ]
        for pt in ring
    ]


def _rasterize_ring(ring: list[list[float]], width: int, height: int) -> np.ndarray:
    """Vectorized point-in-polygon rasterization for pixel centers (x+0.5, y+0.5)."""
    xs_ring = [float(p[0]) for p in ring]
    ys_ring = [float(p[1]) for p in ring]
    min_x = max(0, int(np.floor(min(xs_ring))))
    max_x = min(width, int(np.ceil(max(xs_ring))))
    min_y = max(0, int(np.floor(min(ys_ring))))
    max_y = min(height, int(np.ceil(max(ys_ring))))

    mask = np.zeros((height, width), dtype=bool)
    if min_x >= max_x or min_y >= max_y:
        return mask

    grid_x = np.arange(min_x, max_x, dtype=np.float64) + 0.5
    grid_y = np.arange(min_y, max_y, dtype=np.float64) + 0.5
    xx, yy = np.meshgrid(grid_x, grid_y)
    inside = np.zeros(xx.shape, dtype=bool)

    n = len(ring)
    for i in range(n):
        x1, y1 = float(ring[i][0]), float(ring[i][1])
        x2, y2 = float(ring[(i + 1) % n][0]), float(ring[(i + 1) % n][1])
        crosses = (y1 > yy) != (y2 > yy)
        if np.any(crosses):
            x_intersect = (x2 - x1) * (yy - y1) / (y2 - y1 + 1e-30) + x1
            inside ^= crosses & (xx < x_intersect)

    mask[min_y:max_y, min_x:max_x] = inside
    return mask


def _rasterize_polygon_rings(
    rings: list[list[list[float]]],
    width: int,
    height: int,
    georeference: dict | None = None,
) -> np.ndarray:
    if not rings or len(rings[0]) < 4:
        raise ValueError("Polygon must contain a closed exterior ring with at least 4 vertices")
    use_geo = bool(
        georeference
        and georeference.get("crs") in {"EPSG:4326", "WGS84"}
        and isinstance(georeference.get("bounds"), list)
        and len(georeference["bounds"]) == 4
    )
    outer = _wgs84_ring_to_pixel(rings[0], georeference, width, height) if use_geo else rings[0]
    mask = _rasterize_ring(outer, width, height)
    for hole_ring in rings[1:]:
        if len(hole_ring) >= 4:
            hole = (
                _wgs84_ring_to_pixel(hole_ring, georeference, width, height)
                if use_geo
                else hole_ring
            )
            mask &= ~_rasterize_ring(hole, width, height)
    return mask


def rasterize_geometry_mask(
    geometry_or_aoi: dict,
    width: int,
    height: int,
    georeference: dict | None = None,
) -> np.ndarray:
    """Rasterize a GeoJSON Polygon, MultiPolygon, or geojson_bbox to a (H, W) bool mask.

    When `georeference` with WGS84/EPSG:4326 bounds is supplied, coordinates are
    interpreted as [longitude, latitude] and projected to pixel space; otherwise
    coordinates are treated as pixel [x, y].
    """
    if not isinstance(geometry_or_aoi, dict):
        raise ValueError("Geometry must be a JSON object")

    if geometry_or_aoi.get("type") == "geojson_bbox":
        bbox = geometry_or_aoi.get("bbox") or (geometry_or_aoi.get("geometry") or {}).get("bbox")
        if isinstance(bbox, list) and len(bbox) == 4:
            x0, y0, x1, y1 = bbox
            geometry = {
                "type": "Polygon",
                "coordinates": [[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]],
            }
        else:
            geometry = geometry_or_aoi.get("geometry", geometry_or_aoi)
    else:
        geometry = geometry_or_aoi.get("geometry", geometry_or_aoi)

    gtype = geometry.get("type")
    coords = geometry.get("coordinates") or []
    if gtype == "Polygon":
        return _rasterize_polygon_rings(coords, width, height, georeference)
    if gtype == "MultiPolygon":
        if not coords:
            raise ValueError("MultiPolygon must contain at least one polygon")
        combined = np.zeros((height, width), dtype=bool)
        for poly_rings in coords:
            combined |= _rasterize_polygon_rings(poly_rings, width, height, georeference)
        return combined
    raise ValueError("AOI/plot geometry must be a GeoJSON Polygon or MultiPolygon")
