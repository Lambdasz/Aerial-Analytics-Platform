import type { Polygon } from "../types/aoi";
import { getLocale, INTL_TAG } from "../../../lib/i18n";

/**
 * Converts an array of coordinate rings (LatLng) into a GeoJSON Polygon structure (RFC 7946).
 *
 * Leaflet coordinates use `[lat, lng]`; GeoJSON uses `[lng, lat]`.
 * This function is pure and deterministic, and ensures every ring is closed.
 */
export function latLngsToPolygon(rawRings: unknown): Polygon {
  if (!rawRings || !Array.isArray(rawRings) || rawRings.length === 0) {
    return [];
  }

  // Normalize into Array<Array<{ lat: number; lng: number }>>
  let rings: Array<Array<{ lat: number; lng: number }>> = [];
  const first = rawRings[0] as unknown;

  if (first && typeof first === "object" && "lat" in first && "lng" in first) {
    // 1D: [ { lat, lng }, ... ]
    rings = [rawRings as Array<{ lat: number; lng: number }>];
  } else if (Array.isArray(first)) {
    const firstNested = first[0] as unknown;
    if (
      firstNested &&
      typeof firstNested === "object" &&
      "lat" in firstNested &&
      "lng" in firstNested
    ) {
      // 2D: [ [ { lat, lng }, ... ] ]
      rings = rawRings as Array<Array<{ lat: number; lng: number }>>;
    } else if (Array.isArray(firstNested)) {
      // 3D: [ [ [ { lat, lng }, ... ] ] ] (MultiPolygon outer ring)
      rings = first as Array<Array<{ lat: number; lng: number }>>;
    }
  }

  return rings.map((ring) => {
    const coords = ring.map((ll): [number, number] => [ll.lng, ll.lat]);
    // Ensure the ring is closed (RFC 7946 requirement)
    if (coords.length > 0) {
      const firstCoord = coords[0];
      const lastCoord = coords[coords.length - 1];
      if (firstCoord[0] !== lastCoord[0] || firstCoord[1] !== lastCoord[1]) {
        coords.push([...firstCoord]);
      }
    }
    return coords;
  });
}

/**
 * Estimates the area of a GeoJSON polygon in square meters (m²).
 * Uses metric geodesic calculation so it is comparable with `area_sqm` / real-world area.
 * Used to sort overlapping area layers (largest area underneath, smallest area on top).
 */
export function estimatePolygonArea(coordinates?: number[][][]): number {
  if (!coordinates || coordinates.length === 0 || !coordinates[0] || coordinates[0].length < 3) {
    return 0;
  }
  return calculateGeodesicAreaMeters(coordinates[0] as [number, number][]);
}

/**
 * Converts a Leaflet Polyline LatLng coordinate array into GeoJSON LineString coordinates.
 * Leaflet: [lat, lng], GeoJSON: [lng, lat].
 */
export function latLngsToLineString(rawPoints: unknown): [number, number][] {
  if (!rawPoints || !Array.isArray(rawPoints) || rawPoints.length === 0) {
    return [];
  }
  const points = Array.isArray(rawPoints[0]) ? (rawPoints[0] as unknown[]) : rawPoints;
  const result: [number, number][] = [];
  for (const pt of points) {
    if (pt && typeof pt === "object" && "lat" in pt && "lng" in pt) {
      const ll = pt as { lat: number; lng: number };
      result.push([Number(ll.lng), Number(ll.lat)]);
    } else if (Array.isArray(pt) && pt.length >= 2) {
      result.push([Number(pt[1]), Number(pt[0])]);
    }
  }
  return result;
}

/**
 * Estimates the length of a line in meters using the Haversine formula.
 */
export function calculateLineLengthMeters(coords: [number, number][]): number {
  if (coords.length < 2) return 0;
  let total = 0;
  const R = 6371000;
  for (let i = 0; i < coords.length - 1; i++) {
    const [lon1, lat1] = coords[i];
    const [lon2, lat2] = coords[i + 1];
    const phi1 = (lat1 * Math.PI) / 180;
    const phi2 = (lat2 * Math.PI) / 180;
    const deltaPhi = ((lat2 - lat1) * Math.PI) / 180;
    const deltaLambda = ((lon2 - lon1) * Math.PI) / 180;
    const a =
      Math.sin(deltaPhi / 2) * Math.sin(deltaPhi / 2) +
      Math.cos(phi1) * Math.cos(phi2) * Math.sin(deltaLambda / 2) * Math.sin(deltaLambda / 2);
    const c = 2 * Math.atan2(Math.sqrt(a), Math.sqrt(1 - a));
    total += R * c;
  }
  return total;
}

/**
 * Calculates polygon area in square meters (m²) using a local equirectangular projection.
 */
export function calculateGeodesicAreaMeters(ring: [number, number][]): number {
  if (ring.length < 3) return 0;
  const avgLat = ring.reduce((acc, c) => acc + c[1], 0) / ring.length;
  const metersPerDegreeLat = 111139;
  const metersPerDegreeLon = 111139 * Math.cos((avgLat * Math.PI) / 180);
  let area = 0;
  for (let i = 0; i < ring.length - 1; i++) {
    const [x1, y1] = ring[i];
    const [x2, y2] = ring[i + 1];
    const mx1 = x1 * metersPerDegreeLon;
    const my1 = y1 * metersPerDegreeLat;
    const mx2 = x2 * metersPerDegreeLon;
    const my2 = y2 * metersPerDegreeLat;
    area += mx1 * my2 - mx2 * my1;
  }
  return Math.abs(area) / 2;
}

/**
 * Converts multi-line decimal coordinate text ("lat, lng" or "lat lng") into a GeoJSON [lng, lat] array.
 */
export function parseCoordinatesText(text: string): [number, number][] {
  const lines = text.split("\n");
  const coords: [number, number][] = [];
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const parts = trimmed.split(/[\s,;]+/).filter(Boolean);
    if (parts.length >= 2) {
      const lat = parseFloat(parts[0]);
      const lng = parseFloat(parts[1]);
      if (
        !Number.isNaN(lat) &&
        !Number.isNaN(lng) &&
        lat >= -90 &&
        lat <= 90 &&
        lng >= -180 &&
        lng <= 180
      ) {
        coords.push([lng, lat]);
      }
    }
  }
  return coords;
}

/**
 * Formats an area value in square meters or hectares.
 */
export function formatArea(sqm: number): string {
  if (sqm >= 10_000) {
    return `${(sqm / 10_000).toFixed(2)} ha`;
  }
  return `${sqm.toLocaleString(INTL_TAG[getLocale()], { maximumFractionDigits: 1 })} m²`;
}

/**
 * Formats a perimeter value in meters or kilometers.
 */
export function formatPerimeter(meters: number): string {
  if (meters >= 1_000) {
    return `${(meters / 1_000).toFixed(2)} km`;
  }
  return `${meters.toLocaleString(INTL_TAG[getLocale()], { maximumFractionDigits: 1 })} m`;
}

/**
 * Checks whether a coordinate point lies inside a polygon ring
 * using the Ray-Casting algorithm (Jordan Curve Theorem).
 *
 * @param point Coordinate point in GeoJSON format `[longitude, latitude]`.
 * @param ring GeoJSON polygon boundary ring `[longitude, latitude][]`.
 * @returns `true` if the point lies inside the polygon ring, otherwise `false`.
 */
export function isPointInPolygonRing(point: [number, number], ring: [number, number][]): boolean {
  if (!ring || ring.length < 3) return false;
  const [px, py] = point;
  let isInside = false;

  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];

    // Evaluate horizontal ray intersection extending to the right of the point
    const intersect = yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi;

    if (intersect) {
      isInside = !isInside;
    }
  }

  return isInside;
}

/**
 * Checks whether a `[lng, lat]` coordinate point lies inside a GeoJSON polygon
 * (verifies the outer ring and excludes points inside any inner ring / hole).
 *
 * @param point GeoJSON coordinate point `[longitude, latitude]`.
 * @param polygon GeoJSON polygon (array of rings, where index 0 is the outer ring).
 * @returns `true` if the point lies inside the polygon area, otherwise `false`.
 */
export function isPointInPolygon(
  point: [number, number],
  polygon: [number, number][][] | number[][][],
): boolean {
  if (!polygon || polygon.length === 0 || polygon[0].length < 3) {
    return false;
  }

  // 1. Check the outer ring
  const outerRing = polygon[0] as [number, number][];
  if (!isPointInPolygonRing(point, outerRing)) {
    return false;
  }

  // 2. If inner rings (holes) exist, the point must not lie inside any hole
  for (let i = 1; i < polygon.length; i++) {
    const holeRing = polygon[i] as [number, number][];
    if (isPointInPolygonRing(point, holeRing)) {
      return false;
    }
  }

  return true;
}

/**
 * Validates whether bounding box coordinates fall within valid WGS84 degree ranges (-90..90, -180..180).
 * Prevents the browser / Leaflet from freezing if given projected UTM coordinates (in meters).
 */
export function isValidWgs84Bounds(
  bounds?: [[number, number], [number, number]] | number[][],
): boolean {
  if (!bounds || bounds.length !== 2) return false;
  const [sw, ne] = bounds;
  if (!sw || !ne || sw.length !== 2 || ne.length !== 2) return false;
  const [south, west] = sw;
  const [north, east] = ne;
  if (
    typeof south !== "number" ||
    typeof west !== "number" ||
    typeof north !== "number" ||
    typeof east !== "number" ||
    Number.isNaN(south) ||
    Number.isNaN(west) ||
    Number.isNaN(north) ||
    Number.isNaN(east)
  ) {
    return false;
  }
  return (
    south >= -90 &&
    south <= 90 &&
    north >= -90 &&
    north <= 90 &&
    west >= -180 &&
    west <= 180 &&
    east >= -180 &&
    east <= 180 &&
    south <= north
  );
}
