import { useCallback, useEffect, useState } from "react";
import * as L from "leaflet";
import { measureArea, measureDistance, measurePerimeter } from "../services/api";
import type { Coordinate, Polygon } from "../types/aoi";
import type { LatLngPoint, MeasurementMetrics, MeasurementMode } from "../types/map";
import { translate } from "../../../lib/i18n";

const EMPTY_METRICS: MeasurementMetrics = {
  distanceMeters: null,
  areaSquareMeters: null,
  perimeterMeters: null,
};

/** Pure helper: converts Leaflet `[lat, lng]` to GeoJSON WGS84 `[lng, lat]`. */
export const toGeoJsonCoord = ([lat, lng]: LatLngPoint): Coordinate => [lng, lat];

/** Pure helper: builds 4 rectangle corner points from 2 diagonal corners `[lat, lng]`. */
export const toRectangleCorners = (
  first: LatLngPoint,
  second: LatLngPoint,
): ReadonlyArray<LatLngPoint> => {
  const south = Math.min(first[0], second[0]);
  const north = Math.max(first[0], second[0]);
  const west = Math.min(first[1], second[1]);
  const east = Math.max(first[1], second[1]);
  return [
    [north, west],
    [north, east],
    [south, east],
    [south, west],
  ];
};

/** Pure helper: builds a closed GeoJSON polygon (`ring[0] == ring[last]`) from >= 3 points. */
export const toClosedGeoJsonPolygon = (points: ReadonlyArray<LatLngPoint>): Polygon | null => {
  if (points.length < 3) return null;
  const ring = points.map(toGeoJsonCoord);
  return [[...ring, ring[0]]];
};

/** Pure helper: builds consecutive segment pairs for multi-point distance calculation. */
export const toCoordSegments = (
  points: ReadonlyArray<LatLngPoint>,
): ReadonlyArray<readonly [Coordinate, Coordinate]> =>
  points.slice(0, -1).map((pt, idx) => [toGeoJsonCoord(pt), toGeoJsonCoord(points[idx + 1])]);

/** Pure helper: checks whether Geoman is currently drawing/editing (to avoid click conflicts). */
const isGeomanBusy = (map: L.Map): boolean => {
  const pm = (
    map as L.Map & {
      pm?: { globalDrawModeEnabled?: () => boolean; globalEditModeEnabled?: () => boolean };
    }
  ).pm;
  return Boolean(pm?.globalDrawModeEnabled?.() || pm?.globalEditModeEnabled?.());
};

/**
 * Interactive AOI/Geoman-style spatial measurement hook with real-time point & line previews
 * following mouse movement, without conflicting with AOI's `pm:create`.
 * All geodesic calculations are delegated to the Rust backend via `services/api.ts`.
 */
export function useSpatialMeasurement(map: L.Map, mode: MeasurementMode, onClose: () => void) {
  const [points, setPoints] = useState<ReadonlyArray<LatLngPoint>>([]);
  const [hoverPoint, setHoverPoint] = useState<LatLngPoint | null>(null);
  const [isLocked, setIsLocked] = useState(false);
  const [metrics, setMetrics] = useState<MeasurementMetrics>(EMPTY_METRICS);
  const [isCalculating, setIsCalculating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isActive = mode !== "off";

  // Reset when mode changes (e.g. Distance -> Polygon -> Rectangle or Off)
  const [prevMode, setPrevMode] = useState<MeasurementMode>(mode);
  if (prevMode !== mode) {
    setPrevMode(mode);
    setPoints([]);
    setHoverPoint(null);
    setIsLocked(false);
    setMetrics(EMPTY_METRICS);
    setError(null);
    setIsCalculating(false);
  }

  // Listeners for click, mouse move (live rubber-band), double-click (lock), & Esc
  useEffect(() => {
    if (!isActive) return;

    const container = map.getContainer();
    const previousCursor = container.style.cursor;
    container.style.cursor = !isLocked || mode === "rectangle" ? "crosshair" : previousCursor;
    if (!isLocked || mode === "rectangle") {
      container.classList.add("map-measuring-passthrough");
    }

    const shouldPauseDblClickZoom = !isLocked && mode !== "rectangle";
    if (shouldPauseDblClickZoom) {
      map.doubleClickZoom.disable();
    }

    const handleMapClick = (event: L.LeafletMouseEvent) => {
      if (isGeomanBusy(map)) return;
      const clicked: LatLngPoint = [event.latlng.lat, event.latlng.lng];

      if (mode === "rectangle") {
        setPoints((prev) => {
          if (prev.length === 0 || prev.length >= 2) {
            setIsLocked(false);
            return [clicked];
          }
          setIsLocked(true);
          return [prev[0], clicked];
        });
        setError(null);
        return;
      }

      if (isLocked) return;
      setPoints((prev) => {
        const last = prev[prev.length - 1];
        if (
          last &&
          Math.abs(last[0] - clicked[0]) < 1e-9 &&
          Math.abs(last[1] - clicked[1]) < 1e-9
        ) {
          return prev;
        }
        return [...prev, clicked];
      });
      setError(null);
    };

    const handleMouseMove = (event: L.LeafletMouseEvent) => {
      if (isLocked || isGeomanBusy(map)) {
        setHoverPoint(null);
        return;
      }
      setHoverPoint([event.latlng.lat, event.latlng.lng]);
    };

    const handleMouseOut = () => {
      setHoverPoint(null);
    };

    const handleDoubleClick = (event: L.LeafletMouseEvent) => {
      if (mode === "rectangle" || isLocked || isGeomanBusy(map)) return;
      L.DomEvent.stop(event);
      setIsLocked(true);
      setHoverPoint(null);
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
      }
    };

    map.on("click", handleMapClick);
    map.on("mousemove", handleMouseMove);
    map.on("mouseout", handleMouseOut);
    map.on("dblclick", handleDoubleClick);
    window.addEventListener("keydown", handleKeyDown);

    return () => {
      map.off("click", handleMapClick);
      map.off("mousemove", handleMouseMove);
      map.off("mouseout", handleMouseOut);
      map.off("dblclick", handleDoubleClick);
      window.removeEventListener("keydown", handleKeyDown);
      container.style.cursor = previousCursor;
      container.classList.remove("map-measuring-passthrough");
      if (shouldPauseDblClickZoom) {
        map.doubleClickZoom.enable();
      }
    };
  }, [map, isActive, mode, isLocked, onClose]);

  // Compute geodesic metrics via the Rust backend whenever saved points change
  useEffect(() => {
    if (!isActive) return;

    let cancelled = false;

    const compute = async () => {
      if (mode === "distance") {
        if (points.length < 2) {
          setMetrics(EMPTY_METRICS);
          setIsCalculating(false);
          return;
        }
        setIsCalculating(true);
        const segments = toCoordSegments(points);
        const distances = await Promise.all(segments.map(([a, b]) => measureDistance(a, b)));
        if (cancelled) return;
        const total = distances.reduce((sum, value) => sum + value, 0);
        setMetrics({ distanceMeters: total, areaSquareMeters: null, perimeterMeters: null });
        setError(null);
        setIsCalculating(false);
        return;
      }

      const polygonPoints =
        mode === "rectangle"
          ? points.length >= 2
            ? toRectangleCorners(points[0], points[1])
            : []
          : points;

      const polygon = toClosedGeoJsonPolygon(polygonPoints);
      if (!polygon) {
        setMetrics(EMPTY_METRICS);
        setIsCalculating(false);
        return;
      }

      setIsCalculating(true);
      const [area, perimeter] = await Promise.all([
        measureArea(polygon),
        measurePerimeter(polygon),
      ]);
      if (cancelled) return;
      setMetrics({ distanceMeters: null, areaSquareMeters: area, perimeterMeters: perimeter });
      setError(null);
      setIsCalculating(false);
    };

    void compute().catch((err: unknown) => {
      if (cancelled) return;
      const message =
        err && typeof err === "object" && "message" in err
          ? String(err.message)
          : translate("m03.measure.failed");
      setError(message);
      setIsCalculating(false);
    });

    return () => {
      cancelled = true;
    };
  }, [isActive, mode, points]);

  const undoLastPoint = useCallback(() => {
    setPoints((prev) => prev.slice(0, -1));
    setIsLocked(false);
    setError(null);
  }, []);

  const clearPoints = useCallback(() => {
    setPoints([]);
    setHoverPoint(null);
    setIsLocked(false);
    setMetrics(EMPTY_METRICS);
    setError(null);
  }, []);

  const toggleLock = useCallback(() => {
    setIsLocked((prev) => !prev);
    setHoverPoint(null);
  }, []);

  return {
    points,
    hoverPoint,
    isLocked,
    metrics,
    isCalculating,
    error,
    undoLastPoint,
    clearPoints,
    toggleLock,
  };
}
