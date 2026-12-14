import { METERS_PER_DEG_LAT, metersPerDegreeLon } from "../../../lib/geo";
import type { TargetDescriptorDto } from "../../../types/plugin";
import type { AoiFeature, Polygon } from "../types/aoi";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";
import { isPointInPolygon, isValidWgs84Bounds } from "./geoJson";
import { estimatePhotoBounds, photoFootprintCorners, type LonLat } from "./photoFootprint";

/** WGS84 bounding box in `[minLon, minLat, maxLon, maxLat]` order. */
type Wgs84BBox = [number, number, number, number];

interface MatchedSessionPhoto {
  kind: "session_photo";
  id: string;
  label: string;
  marker: DroneImageMetadata;
  /**
   * Unrotated (north-up) footprint `[minLon, minLat, maxLon, maxLat]` when
   * altitude/GPS exist: the `image_bounds` plugins read, which map pixels on a
   * north-up grid. Matching uses the footprint turned by the camera heading.
   */
  bounds: Wgs84BBox | null;
  mimeType: string;
  overlapRatio: number;
  hasGps: boolean;
  hasAltitude: boolean;
  hasResolution: boolean;
}

interface MatchedOrthomosaic {
  kind: "orthomosaic";
  id: string;
  label: string;
  ortho: StoredImageMetadata;
  /** Georeferenced raster bounds `[minLon, minLat, maxLon, maxLat]`. */
  bounds: Wgs84BBox;
  mimeType: string;
  overlapRatio: number;
}

export type AoiMatchedImagery = MatchedSessionPhoto | MatchedOrthomosaic;

/** Computes the axis-aligned WGS84 bounding box of a GeoJSON polygon outer ring. Pure. */
function polygonBoundingBox(coordinates: Polygon): Wgs84BBox | null {
  const ring = coordinates[0];
  if (!ring || ring.length < 3) return null;

  const [minLon, minLat, maxLon, maxLat] = ring.reduce<Wgs84BBox>(
    ([accMinLon, accMinLat, accMaxLon, accMaxLat], [lon, lat]) =>
      !Number.isFinite(lon) || !Number.isFinite(lat)
        ? [accMinLon, accMinLat, accMaxLon, accMaxLat]
        : [
            Math.min(accMinLon, lon),
            Math.min(accMinLat, lat),
            Math.max(accMaxLon, lon),
            Math.max(accMaxLat, lat),
          ],
    [Infinity, Infinity, -Infinity, -Infinity],
  );

  if (!Number.isFinite(minLon) || minLon >= maxLon || minLat >= maxLat) {
    return null;
  }
  return [minLon, minLat, maxLon, maxLat];
}

/** Converts Leaflet `[[south, west], [north, east]]` into `[minLon, minLat, maxLon, maxLat]`. Pure. */
function leafletBoundsToWgs84(bounds: [[number, number], [number, number]]): Wgs84BBox {
  const [[south, west], [north, east]] = bounds;
  return [
    Math.min(west, east),
    Math.min(south, north),
    Math.max(west, east),
    Math.max(south, north),
  ];
}

/** 2D orientation helper for segment intersection checks. Pure. */
function cross2d(ax: number, ay: number, bx: number, by: number, cx: number, cy: number): number {
  return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
}

/** Checks whether point C lies on closed segment AB (assuming collinearity). Pure. */
function onSegment(
  ax: number,
  ay: number,
  bx: number,
  by: number,
  cx: number,
  cy: number,
): boolean {
  return (
    cx >= Math.min(ax, bx) - 1e-12 &&
    cx <= Math.max(ax, bx) + 1e-12 &&
    cy >= Math.min(ay, by) - 1e-12 &&
    cy <= Math.max(ay, by) + 1e-12
  );
}

/** Checks whether closed 2D segments AB and CD intersect. Pure. */
function segmentsIntersect(
  a: [number, number],
  b: [number, number],
  c: [number, number],
  d: [number, number],
): boolean {
  const d1 = cross2d(c[0], c[1], d[0], d[1], a[0], a[1]);
  const d2 = cross2d(c[0], c[1], d[0], d[1], b[0], b[1]);
  const d3 = cross2d(a[0], a[1], b[0], b[1], c[0], c[1]);
  const d4 = cross2d(a[0], a[1], b[0], b[1], d[0], d[1]);

  if (((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))) {
    return true;
  }
  if (Math.abs(d1) < 1e-12 && onSegment(c[0], c[1], d[0], d[1], a[0], a[1])) return true;
  if (Math.abs(d2) < 1e-12 && onSegment(c[0], c[1], d[0], d[1], b[0], b[1])) return true;
  if (Math.abs(d3) < 1e-12 && onSegment(a[0], a[1], b[0], b[1], c[0], c[1])) return true;
  if (Math.abs(d4) < 1e-12 && onSegment(a[0], a[1], b[0], b[1], d[0], d[1])) return true;
  return false;
}

/** Axis-aligned bounding box of a ring of `[lon, lat]` points. Pure. */
function ringBoundingBox(ring: ReadonlyArray<LonLat>): Wgs84BBox {
  const lons = ring.map(([lon]) => lon);
  const lats = ring.map(([, lat]) => lat);
  return [Math.min(...lons), Math.min(...lats), Math.max(...lons), Math.max(...lats)];
}

/**
 * Checks whether a convex ring of `[lon, lat]` corners (such as a turned photo
 * footprint) intersects a GeoJSON polygon. Pure.
 */
function doesRingIntersectPolygon(ring: ReadonlyArray<LonLat>, polygon: Polygon): boolean {
  const polyBBox = polygonBoundingBox(polygon);
  if (!polyBBox || ring.length < 3) return false;

  const [rMinLon, rMinLat, rMaxLon, rMaxLat] = ringBoundingBox(ring);
  const [pMinLon, pMinLat, pMaxLon, pMaxLat] = polyBBox;

  // Fast AABB rejection
  if (rMaxLon < pMinLon || rMinLon > pMaxLon || rMaxLat < pMinLat || rMinLat > pMaxLat) {
    return false;
  }

  const closedRing: Polygon = [[...ring, ring[0]]];

  // 1. Any vertex of the polygon inside the ring
  const outerRing = polygon[0];
  if (outerRing.some((vertex) => isPointInPolygon(vertex, closedRing))) {
    return true;
  }

  // 2. Any corner (or the centre) of the ring inside the polygon
  const center: [number, number] = [
    ring.reduce((sum, [lon]) => sum + lon, 0) / ring.length,
    ring.reduce((sum, [, lat]) => sum + lat, 0) / ring.length,
  ];
  if (isPointInPolygon(center, polygon)) {
    return true;
  }
  if (ring.some((corner) => isPointInPolygon(corner, polygon))) {
    return true;
  }

  // 3. Any ring edge crosses any outer polygon edge
  return outerRing.slice(0, -1).some((p1, i) => {
    const p2 = outerRing[i + 1];
    return ring.some((r1, j) => segmentsIntersect(p1, p2, r1, ring[(j + 1) % ring.length]));
  });
}

/**
 * Checks whether an axis-aligned WGS84 rectangle `[minLon, minLat, maxLon, maxLat]`
 * intersects a GeoJSON polygon. Pure.
 */
export function doesRectIntersectPolygon(rect: Wgs84BBox, polygon: Polygon): boolean {
  const [minLon, minLat, maxLon, maxLat] = rect;
  return doesRingIntersectPolygon(
    [
      [minLon, minLat],
      [maxLon, minLat],
      [maxLon, maxLat],
      [minLon, maxLat],
    ],
    polygon,
  );
}

/** Removes a duplicated closing vertex and non-finite coordinates from a ring. Pure. */
function openFiniteRing(ring: ReadonlyArray<ReadonlyArray<number>>): LonLat[] {
  const finite = ring
    .filter(([lon, lat]) => Number.isFinite(lon) && Number.isFinite(lat))
    .map(([lon, lat]): LonLat => [lon, lat]);
  if (finite.length < 2) return finite;
  const first = finite[0];
  const last = finite[finite.length - 1];
  return first[0] === last[0] && first[1] === last[1] ? finite.slice(0, -1) : finite;
}

/** Projects a ring of `[lon, lat]` coordinates into local meters around `(refLon, refLat)`. Pure. */
function toLocalMeters(
  ring: ReadonlyArray<LonLat>,
  refLon: number,
  refLat: number,
  lonScale: number,
): LonLat[] {
  return ring.map(([lon, lat]) => [(lon - refLon) * lonScale, (lat - refLat) * METERS_PER_DEG_LAT]);
}

/** Signed area of a simple 2D polygon ring via the shoelace formula (positive = CCW). Pure. */
function signedRingArea(ring: ReadonlyArray<LonLat>): number {
  if (ring.length < 3) return 0;
  const twiceArea = ring.reduce((sum, [x1, y1], i) => {
    const [x2, y2] = ring[(i + 1) % ring.length];
    return sum + (x1 * y2 - x2 * y1);
  }, 0);
  return twiceArea / 2;
}

/** Clips a 2D polygon against the left half-plane of directed edge `edgeStart -> edgeEnd`. Pure. */
function clipPolygonAgainstHalfPlane(
  subject: ReadonlyArray<LonLat>,
  edgeStart: LonLat,
  edgeEnd: LonLat,
): LonLat[] {
  if (subject.length < 3) return [];
  return subject.flatMap((end, i): LonLat[] => {
    const start = subject[(i - 1 + subject.length) % subject.length];
    const dStart = cross2d(edgeStart[0], edgeStart[1], edgeEnd[0], edgeEnd[1], start[0], start[1]);
    const dEnd = cross2d(edgeStart[0], edgeStart[1], edgeEnd[0], edgeEnd[1], end[0], end[1]);
    const startInside = dStart >= 0;
    const endInside = dEnd >= 0;

    if (startInside && endInside) return [end];
    if (startInside === endInside) return [];

    const t = dStart / (dStart - dEnd);
    const intersection: LonLat = [
      start[0] + t * (end[0] - start[0]),
      start[1] + t * (end[1] - start[1]),
    ];
    return endInside ? [intersection, end] : [intersection];
  });
}

/**
 * Clips an arbitrary simple polygon against a convex clip ring using Sutherland–Hodgman.
 * Normalizes the clip ring to counter-clockwise winding before clipping. Pure.
 */
function clipPolygonByConvexRing(
  subject: ReadonlyArray<LonLat>,
  clipRing: ReadonlyArray<LonLat>,
): LonLat[] {
  if (subject.length < 3 || clipRing.length < 3) return [];
  const ccwClip = signedRingArea(clipRing) < 0 ? [...clipRing].reverse() : clipRing;
  return ccwClip.reduce<LonLat[]>(
    (current, edgeStart, i) =>
      current.length < 3
        ? []
        : clipPolygonAgainstHalfPlane(current, edgeStart, ccwClip[(i + 1) % ccwClip.length]),
    [...subject],
  );
}

/**
 * Computes the exact fraction `[0..1]` of a GeoJSON AOI polygon covered by a convex
 * `[lon, lat]` ring (such as a camera-rotated photo footprint or orthomosaic rectangle).
 * Accounts for arbitrary AOI shapes (including triangles and concave polygons) and holes. Pure.
 */
export function estimateRingOverlapRatio(
  clipRing: ReadonlyArray<LonLat>,
  polygon: Polygon,
): number {
  const outer = polygon[0] ? openFiniteRing(polygon[0]) : [];
  const clip = openFiniteRing(clipRing);
  if (outer.length < 3 || clip.length < 3) return 0;

  const [refLon, refLat] = outer[0];
  const lonScale = metersPerDegreeLon(refLat);
  const outerLocal = toLocalMeters(outer, refLon, refLat, lonScale);
  const clipLocal = toLocalMeters(clip, refLon, refLat, lonScale);
  const holesLocal = polygon
    .slice(1)
    .map((hole) => toLocalMeters(openFiniteRing(hole), refLon, refLat, lonScale))
    .filter((hole) => hole.length >= 3);

  const outerArea = Math.abs(signedRingArea(outerLocal));
  const holesArea = holesLocal.reduce((sum, hole) => sum + Math.abs(signedRingArea(hole)), 0);
  const aoiArea = outerArea - holesArea;
  if (aoiArea <= 0) return 0;

  const interOuter = Math.abs(signedRingArea(clipPolygonByConvexRing(outerLocal, clipLocal)));
  const interHoles = holesLocal.reduce(
    (sum, hole) => sum + Math.abs(signedRingArea(clipPolygonByConvexRing(hole, clipLocal))),
    0,
  );
  const interArea = Math.max(0, interOuter - interHoles);

  return Math.max(0, Math.min(1, interArea / aoiArea));
}

/**
 * Computes the exact fraction `[0..1]` of the AOI polygon covered by axis-aligned `rect`. Pure.
 */
export function estimateBboxOverlapRatio(rect: Wgs84BBox, polygon: Polygon): number {
  const [minLon, minLat, maxLon, maxLat] = rect;
  return estimateRingOverlapRatio(
    [
      [minLon, minLat],
      [maxLon, minLat],
      [maxLon, maxLat],
      [minLon, maxLat],
    ],
    polygon,
  );
}

/** Infers MIME type from a file path or format token. Pure. */
function inferImageMimeType(pathOrName: string, formatHint?: string | null): string {
  const fmt = (formatHint ?? "").toLowerCase();
  const ext = pathOrName.split(".").pop()?.toLowerCase() ?? "";
  if (fmt === "png" || ext === "png") return "image/png";
  if (fmt === "tiff" || fmt === "tif" || ext === "tif" || ext === "tiff") return "image/tiff";
  return "image/jpeg";
}

/**
 * Finds all session flight photos and saved orthomosaics that spatially intersect an AOI.
 * Results are ranked with orthomosaics first (highest overlap), followed by session photos
 * (highest overlap). Pure.
 */
export function findImageryForAoi(
  aoi: AoiFeature,
  markers: ReadonlyArray<DroneImageMetadata>,
  hiddenPhotoIds: ReadonlySet<string> | undefined,
  orthoImages: ReadonlyArray<StoredImageMetadata>,
): AoiMatchedImagery[] {
  const polygon = aoi.geometry.coordinates;
  if (!polygon || polygon.length === 0 || polygon[0].length < 3) {
    return [];
  }

  const matchedOrthos = orthoImages
    .flatMap((ortho): MatchedOrthomosaic[] => {
      if (
        ortho.is_corrupted ||
        ortho.category === "raster" ||
        ortho.file_path?.includes("result_image") ||
        !ortho.id ||
        !ortho.bounds ||
        !isValidWgs84Bounds(ortho.bounds)
      ) {
        return [];
      }

      const rect = leafletBoundsToWgs84(ortho.bounds);
      if (!doesRectIntersectPolygon(rect, polygon)) return [];

      return [
        {
          kind: "orthomosaic",
          id: ortho.id,
          label: ortho.filename || ortho.id,
          ortho,
          bounds: rect,
          // Clipped orthomosaic staging outputs are written as PNG by `prepare_aoi_ortho_clip`.
          mimeType: "image/png",
          overlapRatio: estimateBboxOverlapRatio(rect, polygon),
        },
      ];
    })
    .sort((a, b) => b.overlapRatio - a.overlapRatio);

  const matchedPhotos = markers
    .flatMap((marker): MatchedSessionPhoto[] => {
      if (!marker.file_path || hiddenPhotoIds?.has(marker.image_id)) return [];

      const hasGps = Number.isFinite(marker.latitude) && Number.isFinite(marker.longitude);
      const hasAltitude = Number.isFinite(marker.altitude_agl) && marker.altitude_agl > 0;
      const hasResolution =
        marker.width != null && marker.height != null && marker.width > 0 && marker.height > 0;

      const rawBounds = estimatePhotoBounds(marker);
      const rect = rawBounds ? leafletBoundsToWgs84(rawBounds) : null;
      const footprint = photoFootprintCorners(marker);

      const centerInside = hasGps && isPointInPolygon([marker.longitude, marker.latitude], polygon);
      const footprintIntersects =
        footprint !== null && doesRingIntersectPolygon(footprint, polygon);

      if (!centerInside && !footprintIntersects) return [];

      const overlapRatio = footprint
        ? estimateRingOverlapRatio(footprint, polygon)
        : centerInside
          ? 0.5
          : 0;

      return [
        {
          kind: "session_photo",
          id: marker.image_id,
          label: marker.file_name || marker.file_path.split(/[/\\]/).pop() || marker.image_id,
          marker,
          bounds: rect,
          mimeType: inferImageMimeType(marker.file_path),
          overlapRatio,
          hasGps,
          hasAltitude,
          hasResolution,
        },
      ];
    })
    .sort((a, b) => b.overlapRatio - a.overlapRatio);

  return [...matchedOrthos, ...matchedPhotos];
}

/** Projects a matched imagery candidate into a Plugin Registry compatibility descriptor. Pure. */
export function toTargetDescriptor(imagery: AoiMatchedImagery): TargetDescriptorDto {
  if (imagery.kind === "orthomosaic") {
    return {
      granularity: "single_image",
      mime_type: imagery.mimeType,
      has_gps: true,
      has_altitude: false,
      has_aoi: true,
      has_resolution: true,
    };
  }
  return {
    granularity: "single_image",
    mime_type: imagery.mimeType,
    has_gps: imagery.hasGps,
    has_altitude: imagery.hasAltitude,
    has_aoi: true,
    has_resolution: imagery.hasResolution || true,
  };
}
