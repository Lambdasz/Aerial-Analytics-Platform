import { describe, expect, it } from "vitest";
import type { AoiFeature } from "../types/aoi";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";
import {
  doesRectIntersectPolygon,
  estimateBboxOverlapRatio,
  estimateRingOverlapRatio,
  findImageryForAoi,
  toTargetDescriptor,
} from "./aoiImageryMatcher";

function makeAoi(coords: [number, number][]): AoiFeature {
  return {
    type: "Feature",
    properties: {
      aoi_id: "aoi-test-1",
      name: "Test AOI",
      aoi_type: "Area Penelitian",
      calculated_area_sq_m: 10_000,
      perimeter_m: 400,
      created_at: "2026-12-04T00:00:00Z",
    },
    geometry: {
      type: "Polygon",
      coordinates: [coords],
    },
  };
}

function makeMarker(overrides: Partial<DroneImageMetadata> = {}): DroneImageMetadata {
  return {
    image_id: "img-1",
    session_id: "sess-1",
    file_name: "DJI_0001.JPG",
    latitude: -1.244,
    longitude: 116.853,
    altitude_agl: 100,
    heading_deg: 0,
    thumbnail_url: "",
    file_path: "D:/library/DJI_0001.JPG",
    width: 4000,
    height: 3000,
    ...overrides,
  };
}

function makeOrtho(overrides: Partial<StoredImageMetadata> = {}): StoredImageMetadata {
  return {
    id: "ortho-1",
    filename: "ortho_site.tif",
    category: "ortho",
    size_bytes: 1024,
    bounds: [
      [-1.246, 116.851],
      [-1.242, 116.855],
    ],
    ...overrides,
  };
}

describe("aoiImageryMatcher", () => {
  const aoi = makeAoi([
    [116.852, -1.245],
    [116.854, -1.245],
    [116.854, -1.243],
    [116.852, -1.243],
    [116.852, -1.245],
  ]);

  it("detects intersection when a polygon lies completely inside a larger rectangle", () => {
    expect(
      doesRectIntersectPolygon([116.85, -1.247, 116.856, -1.241], aoi.geometry.coordinates),
    ).toBe(true);
  });

  it("rejects disjoint rectangles outside the AOI", () => {
    expect(
      doesRectIntersectPolygon([116.86, -1.245, 116.862, -1.243], aoi.geometry.coordinates),
    ).toBe(false);
  });

  it("computes clamped overlap ratio between 0 and 1", () => {
    const full = estimateBboxOverlapRatio(
      [116.85, -1.247, 116.856, -1.241],
      aoi.geometry.coordinates,
    );
    expect(full).toBe(1);

    const half = estimateBboxOverlapRatio(
      [116.853, -1.245, 116.855, -1.243],
      aoi.geometry.coordinates,
    );
    expect(half).toBeCloseTo(0.5, 4);
  });

  it("ranks orthomosaics before session photos and skips hidden or raster-category items", () => {
    const insideMarker = makeMarker({ image_id: "img-in" });
    const hiddenMarker = makeMarker({ image_id: "img-hidden" });
    const outsideMarker = makeMarker({
      image_id: "img-out",
      latitude: -1.3,
      longitude: 116.9,
    });
    const ortho = makeOrtho({ id: "ortho-valid" });
    const rasterResult = makeOrtho({ id: "raster-ignored", category: "raster" });

    const matched = findImageryForAoi(
      aoi,
      [insideMarker, hiddenMarker, outsideMarker],
      new Set(["img-hidden"]),
      [ortho, rasterResult],
    );

    expect(matched.map((m) => m.id)).toEqual(["ortho-valid", "img-in"]);
    expect(matched[0].kind).toBe("orthomosaic");
    expect(matched[1].kind).toBe("session_photo");
  });

  it("builds valid TargetDescriptorDto values for both imagery kinds", () => {
    const matched = findImageryForAoi(aoi, [makeMarker()], undefined, [makeOrtho()]);
    expect(toTargetDescriptor(matched[0])).toEqual({
      granularity: "single_image",
      mime_type: "image/png",
      has_gps: true,
      has_altitude: false,
      has_aoi: true,
      has_resolution: true,
    });
    expect(toTargetDescriptor(matched[1])).toEqual({
      granularity: "single_image",
      mime_type: "image/jpeg",
      has_gps: true,
      has_altitude: true,
      has_aoi: true,
      has_resolution: true,
    });
  });

  it("computes exact polygon overlap for triangular AOIs instead of AABB overlap", () => {
    // Right triangle with vertices (0, 0), (2, 0), (0, 2) scaled to small degrees.
    // Left half x in [0, 1] holds 75% of the triangle area; right half x in [1, 2] holds 25%.
    const triangle = makeAoi([
      [116.85, -1.245],
      [116.852, -1.245],
      [116.85, -1.243],
      [116.85, -1.245],
    ]);

    expect(
      estimateBboxOverlapRatio([116.85, -1.245, 116.851, -1.243], triangle.geometry.coordinates),
    ).toBeCloseTo(0.75, 4);
    expect(
      estimateBboxOverlapRatio([116.851, -1.245, 116.852, -1.243], triangle.geometry.coordinates),
    ).toBeCloseTo(0.25, 4);
  });

  it("computes exact overlap for rotated footprints regardless of clip ring winding order", () => {
    // Square AOI centered at (116.853, -1.244) with side 0.002 deg.
    // Inscribed diamond (45° rotated square) has half the area of the bounding square.
    const diamondCcw: [number, number][] = [
      [116.853, -1.245],
      [116.854, -1.244],
      [116.853, -1.243],
      [116.852, -1.244],
    ];
    const diamondCw = [...diamondCcw].reverse();

    expect(estimateRingOverlapRatio(diamondCcw, aoi.geometry.coordinates)).toBeCloseTo(0.5, 4);
    expect(estimateRingOverlapRatio(diamondCw, aoi.geometry.coordinates)).toBeCloseTo(0.5, 4);
    expect(
      estimateRingOverlapRatio(
        [
          [116.86, -1.245],
          [116.862, -1.245],
          [116.862, -1.243],
          [116.86, -1.243],
        ],
        aoi.geometry.coordinates,
      ),
    ).toBe(0);
  });

  it("computes exact overlap for concave AOI polygons", () => {
    // L-shaped polygon occupying 3 of 4 unit cells (missing top-right quadrant).
    const lShape = makeAoi([
      [116.85, -1.246],
      [116.852, -1.246],
      [116.852, -1.245],
      [116.851, -1.245],
      [116.851, -1.244],
      [116.85, -1.244],
      [116.85, -1.246],
    ]);

    // Covering only the missing top-right quadrant yields 0% overlap.
    expect(
      estimateBboxOverlapRatio([116.851, -1.245, 116.852, -1.244], lShape.geometry.coordinates),
    ).toBeCloseTo(0, 5);
    // Covering the right half hits only the bottom-right cell = 1/3 of L-shape area.
    expect(
      estimateBboxOverlapRatio([116.851, -1.246, 116.852, -1.244], lShape.geometry.coordinates),
    ).toBeCloseTo(1 / 3, 4);
  });

  it("does not report 100% coverage when a rotated photo barely clips a triangular AOI", () => {
    // Reproduces the 123°-heading photo near a triangle AOI where the photo's
    // axis-aligned bounding box encloses the entire triangle (old AABB logic -> 100%),
    // while the actual rotated frame only grazes one corner of the triangle.
    const triangleAoi = makeAoi([
      [98.9841, -1.1058],
      [98.9841, -1.108],
      [98.9862, -1.1072],
      [98.9841, -1.1058],
    ]);

    // 4:3 photo centered at (-1.1089, 98.9871) rotated 123°:
    // its rotated AABB spans ~[98.9838..98.9904, -1.1124..-1.1054] (enclosing the whole AOI),
    // yet only the SE tip (98.9862, -1.1072) crosses inside the rotated NW edge.
    const grazingPhoto = makeMarker({
      image_id: "img-grazing",
      file_name: "DJI_0068.JPG",
      latitude: -1.1089,
      longitude: 98.9871,
      altitude_agl: 500,
      heading_deg: 123,
      footprint_bounds: [98.9843, -1.111, 98.9899, -1.1068],
    });

    // Photo centered directly over the triangle covering the full AOI.
    const centeredPhoto = makeMarker({
      image_id: "img-centered",
      file_name: "DJI_0070.JPG",
      latitude: -1.107,
      longitude: 98.9848,
      altitude_agl: 500,
      heading_deg: 123,
      footprint_bounds: [98.982, -1.1091, 98.9876, -1.1049],
    });

    const matched = findImageryForAoi(triangleAoi, [grazingPhoto, centeredPhoto], undefined, []);

    expect(matched.map((item) => item.id)).toEqual(["img-centered", "img-grazing"]);
    expect(matched[0].overlapRatio).toBeGreaterThan(0.95);
    expect(matched[1].overlapRatio).toBeGreaterThan(0);
    expect(matched[1].overlapRatio).toBeLessThan(0.25);
  });
});
