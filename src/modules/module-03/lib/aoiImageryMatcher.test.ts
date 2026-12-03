import { describe, expect, it } from "vitest";
import type { AoiFeature } from "../types/aoi";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";
import {
  doesRectIntersectPolygon,
  estimateBboxOverlapRatio,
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
});
