/**
 * Map-side WGS84 helpers, the frontend counterpart of the `aap-geo` crate.
 *
 * Photo footprints are not computed here: the backend derives each photo's
 * north-up box once (`aap_geo::photo_bounds`) and sends it as
 * `footprint_bounds` / `footprintBounds`. This file only holds what the map
 * needs to turn and draw that box, in the same local equirectangular frame.
 */

/** Metres in one degree of latitude (and of longitude at the equator). */
export const METERS_PER_DEG_LAT = 111_320;

/** A `[longitude, latitude]` pair. */
export type LonLat = [number, number];

/** `[min_lon, min_lat, max_lon, max_lat]`, the order of `image_bounds` and `metadata.bounds`. */
export type LonLatBounds = readonly [number, number, number, number];

/** A Leaflet-style box `[[south, west], [north, east]]`. */
export type LatLngBox = [[number, number], [number, number]];

/** `cos(lat)`, floored near the poles exactly like the crate. Pure. */
export function cosLat(lat: number): number {
  return Math.max(Math.abs(Math.cos((lat * Math.PI) / 180)), 0.01);
}

/** Metres in one degree of longitude at `lat`. Pure. */
export function metersPerDegreeLon(lat: number): number {
  return METERS_PER_DEG_LAT * cosLat(lat);
}

/**
 * Turns a `[lon, lat]` point by `degrees` clockwise about `center`, in a local
 * metric frame so ground distances and angles are kept. Pure.
 */
export function rotateLonLat(point: LonLat, center: LonLat, degrees: number): LonLat {
  if (!Number.isFinite(degrees) || degrees % 360 === 0) return point;
  const cos = cosLat(center[1]);
  const east = (point[0] - center[0]) * cos;
  const north = point[1] - center[1];
  const theta = (degrees * Math.PI) / 180;
  // Clockwise on the map: north turns toward east.
  const rotatedEast = east * Math.cos(theta) + north * Math.sin(theta);
  const rotatedNorth = -east * Math.sin(theta) + north * Math.cos(theta);
  return [center[0] + rotatedEast / cos, center[1] + rotatedNorth];
}

/** Whether a value is four finite numbers with `min < max` on both axes. Pure. */
export function isLonLatBounds(value: unknown): value is LonLatBounds {
  return (
    Array.isArray(value) &&
    value.length === 4 &&
    value.every((v) => typeof v === "number" && Number.isFinite(v)) &&
    value[2] > value[0] &&
    value[3] > value[1]
  );
}

/** Backend bounds as a {@link LonLatBounds}, or null when absent or invalid. Pure. */
export function lonLatBounds(value: unknown): LonLatBounds | null {
  return isLonLatBounds(value) ? value : null;
}

/** `[min_lon, min_lat, max_lon, max_lat]` → Leaflet `[[south, west], [north, east]]`. Pure. */
export function toLatLngBox([west, south, east, north]: LonLatBounds): LatLngBox {
  return [
    [south, west],
    [north, east],
  ];
}
