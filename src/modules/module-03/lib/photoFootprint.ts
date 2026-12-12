import type { DroneImageMetadata } from "../types/marker";

const METERS_PER_DEG_LAT = 111_320;

/** Assumed horizontal field of view of the mapping camera (no sensor data in DB). */
const ASSUMED_HFOV_DEG = 60;

/** Fallback height/width ratio when the row has no dimensions (4:3). */
const DEFAULT_ASPECT = 0.75;

/**
 * Footprint for one flight photo.
 *
 * When Module 1 stored a GSD for the image (from its focal length and
 * altitude), the footprint is `width_px · gsd_m` by `height_px · gsd_m`, the
 * same scale the plugins use. Otherwise it is an estimate:
 * `width_m = 2 · altitude · tan(HFOV/2)`, with height from the pixel aspect
 * ratio. Neighbouring frames overlap heavily — that is how mapping surveys
 * are flown — and the overlap is kept on purpose: shrinking frames to tile
 * edge to edge would misplace analysis results on the map.
 *
 * This box is the *unrotated* footprint: north-up, centred on the photo, with
 * the photo's ground width east–west. It is what plugins receive as
 * `image_bounds`, because they map pixels to coordinates on a north-up grid.
 * The true footprint is this box turned by the camera heading about its
 * centre: see {@link photoFootprintCorners} and {@link photoRotationDeg}.
 *
 * Null when altitude or position is missing.
 */
export function estimatePhotoBounds(
  image: DroneImageMetadata,
): [[number, number], [number, number]] | null {
  const alt = image.altitude_agl;
  const hasPosition = Number.isFinite(image.latitude) && Number.isFinite(image.longitude);
  if (!hasPosition) return null;

  const gsd = image.gsd_m;
  const hasPixels = !!image.width && !!image.height && image.width > 0 && image.height > 0;
  let widthM: number;
  let heightM: number;
  if (typeof gsd === "number" && gsd > 0 && hasPixels) {
    widthM = image.width! * gsd;
    heightM = image.height! * gsd;
  } else {
    if (!Number.isFinite(alt) || alt <= 0) return null;
    widthM = 2 * alt * Math.tan(((ASSUMED_HFOV_DEG / 2) * Math.PI) / 180);
    const aspect = hasPixels ? image.height! / image.width! : DEFAULT_ASPECT;
    heightM = widthM * aspect;
  }

  const dLat = heightM / METERS_PER_DEG_LAT;
  const dLon = widthM / (METERS_PER_DEG_LAT * Math.cos((image.latitude * Math.PI) / 180));

  return [
    [image.latitude - dLat / 2, image.longitude - dLon / 2],
    [image.latitude + dLat / 2, image.longitude + dLon / 2],
  ];
}

/** A `[longitude, latitude]` pair. */
export type LonLat = [number, number];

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
  const cosLat = Math.cos((image.latitude * Math.PI) / 180);
  const halfHeightM = ((north - south) / 2) * METERS_PER_DEG_LAT;
  const halfWidthM = ((east - west) / 2) * METERS_PER_DEG_LAT * cosLat;
  const theta = (photoRotationDeg(image) * Math.PI) / 180;
  // Unit vectors of the image's right and up directions in (east, north).
  const right = [Math.cos(theta), -Math.sin(theta)];
  const up = [Math.sin(theta), Math.cos(theta)];
  const corner = (x: number, y: number): LonLat => {
    const eastM = x * halfWidthM * right[0] + y * halfHeightM * up[0];
    const northM = x * halfWidthM * right[1] + y * halfHeightM * up[1];
    return [
      image.longitude + eastM / (METERS_PER_DEG_LAT * cosLat),
      image.latitude + northM / METERS_PER_DEG_LAT,
    ];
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
 * Turns a `[lon, lat]` point by `degrees` clockwise about `center`, in a local
 * metric (equirectangular) frame so ground distances and angles are kept.
 * Pure.
 */
export function rotateLonLat(point: LonLat, center: LonLat, degrees: number): LonLat {
  if (degrees % 360 === 0) return point;
  const cosLat = Math.cos((center[1] * Math.PI) / 180);
  const east = (point[0] - center[0]) * cosLat;
  const north = point[1] - center[1];
  const theta = (degrees * Math.PI) / 180;
  // Clockwise on the map: north turns toward east.
  const rotatedEast = east * Math.cos(theta) + north * Math.sin(theta);
  const rotatedNorth = -east * Math.sin(theta) + north * Math.cos(theta);
  return [center[0] + rotatedEast / cosLat, center[1] + rotatedNorth];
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
