import {
  lonLatBounds,
  metersPerDegreeLon,
  METERS_PER_DEG_LAT,
  rotateLonLat,
  toLatLngBox,
} from "../../../lib/geo";
import type { LonLat } from "../../../lib/geo";
import type { DroneImageMetadata } from "../types/marker";

export { rotateLonLat };
export type { LonLat };

/**
 * Footprint for one flight photo, as a Leaflet `[[south, west], [north, east]]` box.
 *
 * The box comes from the backend (`footprint_bounds`, computed once by
 * `aap_geo::photo_bounds` from the photo's position, pixel size and Module 1's
 * GSD, else its altitude with an assumed 60° field of view). Plugins receive
 * the same box, so map overlays line up with plugin output. Neighbouring
 * frames overlap heavily, which is how mapping surveys are flown; the overlap
 * is kept on purpose.
 *
 * This box is the *unrotated* footprint: north-up, centred on the photo, with
 * the photo's ground width east–west. It is what plugins receive as
 * `image_bounds`, because they map pixels to coordinates on a north-up grid.
 * The true footprint is this box turned by the camera heading about its
 * centre: see {@link photoFootprintCorners} and {@link photoRotationDeg}.
 *
 * Null when the backend could not build one (no position or scale).
 */
export function estimatePhotoBounds(
  image: Pick<DroneImageMetadata, "footprint_bounds">,
): [[number, number], [number, number]] | null {
  const bounds = lonLatBounds(image.footprint_bounds);
  return bounds ? toLatLngBox(bounds) : null;
}

/**
 * Degrees the photo is turned clockwise from north on the map: the camera
 * heading Module 1 stored, or 0 (north-up) when the photo records none.
 */
export function photoRotationDeg(image: Pick<DroneImageMetadata, "heading_deg">): number {
  const heading = image.heading_deg;
  return typeof heading === "number" && Number.isFinite(heading)
    ? ((heading % 360) + 360) % 360
    : 0;
}

/**
 * The photo's ground footprint as four `[lon, lat]` corners in image order
 * (top-left, top-right, bottom-right, bottom-left): the box from
 * {@link estimatePhotoBounds} turned by {@link photoRotationDeg} about its
 * centre, since the top edge of a nadir photo faces the camera heading.
 * Null when the photo has no footprint.
 */
export function photoFootprintCorners(image: DroneImageMetadata): LonLat[] | null {
  const box = estimatePhotoBounds(image);
  if (!box) return null;
  const [[south, west], [north, east]] = box;
  const lonScale = metersPerDegreeLon(image.latitude);
  const halfHeightM = ((north - south) / 2) * METERS_PER_DEG_LAT;
  const halfWidthM = ((east - west) / 2) * lonScale;
  const theta = (photoRotationDeg(image) * Math.PI) / 180;
  // Unit vectors of the image's right and up directions in (east, north).
  const right = [Math.cos(theta), -Math.sin(theta)];
  const up = [Math.sin(theta), Math.cos(theta)];
  const corner = (x: number, y: number): LonLat => {
    const eastM = x * halfWidthM * right[0] + y * halfHeightM * up[0];
    const northM = x * halfWidthM * right[1] + y * halfHeightM * up[1];
    return [image.longitude + eastM / lonScale, image.latitude + northM / METERS_PER_DEG_LAT];
  };
  return [corner(-1, 1), corner(1, 1), corner(1, -1), corner(-1, -1)];
}

/** Centre and turn of a photo, enough to move coordinates in and out of its frame. */
export interface PhotoFrame {
  /** Photo centre `[lon, lat]`, also the centre of its unrotated box. */
  center: LonLat;
  /** Degrees the photo is turned clockwise from north. */
  rotationDeg: number;
}

/** The frame of a photo, or null when it has no position. */
export function photoFrame(
  image: Pick<DroneImageMetadata, "latitude" | "longitude" | "heading_deg">,
): PhotoFrame | null {
  if (!Number.isFinite(image.latitude) || !Number.isFinite(image.longitude)) return null;
  return { center: [image.longitude, image.latitude], rotationDeg: photoRotationDeg(image) };
}

/**
 * Moves a true map position into the photo's unrotated frame: the frame
 * plugins work in, where the photo is the north-up `image_bounds` box. Pure.
 */
export function toPhotoFrame(point: LonLat, frame: PhotoFrame): LonLat {
  return rotateLonLat(point, frame.center, -frame.rotationDeg);
}

/** Moves a position from the photo's unrotated frame back to the map. Pure. */
export function fromPhotoFrame(point: LonLat, frame: PhotoFrame): LonLat {
  return rotateLonLat(point, frame.center, frame.rotationDeg);
}

/** A photo frame from loose fields (e.g. a Module 1 row); null without a position. */
export function makePhotoFrame(
  longitude: number | null | undefined,
  latitude: number | null | undefined,
  headingDeg: number | null | undefined,
): PhotoFrame | null {
  if (typeof longitude !== "number" || typeof latitude !== "number") return null;
  return photoFrame({ longitude, latitude, heading_deg: headingDeg ?? null });
}

/** Whether a frame turns anything, i.e. moving into it changes coordinates. */
export function isTurned(frame: PhotoFrame | null | undefined): frame is PhotoFrame {
  return !!frame && frame.rotationDeg % 360 !== 0;
}

/** Moves every ring of a GeoJSON polygon's coordinates into the photo frame. Pure. */
export function polygonToPhotoFrame(
  coordinates: ReadonlyArray<ReadonlyArray<ReadonlyArray<number>>>,
  frame: PhotoFrame,
): LonLat[][] {
  return coordinates.map((ring) => ring.map(([lon, lat]) => toPhotoFrame([lon, lat], frame)));
}

/**
 * The `photoFrame` argument of `publish_plugin_run`, or null when the frame
 * turns nothing (the backend then stores plugin output as it came).
 */
export function photoFrameArgs(
  frame: PhotoFrame | null | undefined,
): { centerLon: number; centerLat: number; rotationDeg: number } | null {
  return isTurned(frame)
    ? { centerLon: frame.center[0], centerLat: frame.center[1], rotationDeg: frame.rotationDeg }
    : null;
}
