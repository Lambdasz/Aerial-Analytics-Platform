import { describe, expect, it } from "vitest";

import { METERS_PER_DEG_LAT, metersPerDegreeLon } from "../../../lib/geo";
import type { DroneImageMetadata } from "../types/marker";
import {
  estimatePhotoBounds,
  photoFootprintCorners,
  photoFrame,
  photoRotationDeg,
  toPhotoFrame,
} from "./photoFootprint";

/**
 * A photo with the footprint the backend would send: a north-up box of
 * `sizeM` metres (default 4000 × 3000 px at 2 cm/px) around its GPS point.
 * `null` stands for a photo the backend could not place.
 */
function photo(
  overrides: Partial<DroneImageMetadata>,
  sizeM: [number, number] | null = [80, 60],
): DroneImageMetadata {
  const base: DroneImageMetadata = {
    image_id: "img",
    file_name: "a.jpg",
    latitude: 0,
    longitude: 100,
    altitude_agl: 100,
    heading_deg: 0,
    thumbnail_url: "",
    width: 4000,
    height: 3000,
    ...overrides,
  };
  if (!sizeM) return { ...base, footprint_bounds: null };
  const halfLon = sizeM[0] / 2 / metersPerDegreeLon(base.latitude);
  const halfLat = sizeM[1] / 2 / METERS_PER_DEG_LAT;
  return {
    ...base,
    footprint_bounds: [
      base.longitude - halfLon,
      base.latitude - halfLat,
      base.longitude + halfLon,
      base.latitude + halfLat,
    ],
  };
}

describe("estimatePhotoBounds", () => {
  it("draws the backend footprint as a Leaflet box", () => {
    const image = photo({});
    const [west, south, east, north] = image.footprint_bounds!;
    expect(estimatePhotoBounds(image)).toEqual([
      [south, west],
      [north, east],
    ]);
  });

  it("is null without a valid backend footprint", () => {
    expect(estimatePhotoBounds(photo({}, null))).toBeNull();
    expect(estimatePhotoBounds({ footprint_bounds: [1, 0, 0, 1] })).toBeNull();
    expect(estimatePhotoBounds({})).toBeNull();
  });
});

/** Corner offset from the photo centre in metres, as [east, north]. */
function offsetM(corner: [number, number], image: DroneImageMetadata): [number, number] {
  return [
    (corner[0] - image.longitude) * metersPerDegreeLon(image.latitude),
    (corner[1] - image.latitude) * METERS_PER_DEG_LAT,
  ];
}

describe("photoRotationDeg", () => {
  it("normalises the heading and treats a missing one as north-up", () => {
    expect(photoRotationDeg({ heading_deg: -90 })).toBe(270);
    expect(photoRotationDeg({ heading_deg: 450 })).toBe(90);
    expect(photoRotationDeg({ heading_deg: null })).toBe(0);
    expect(photoRotationDeg({ heading_deg: Number.NaN })).toBe(0);
  });
});

describe("photoFootprintCorners", () => {
  it("matches the north-up box when the heading is 0 or missing", () => {
    [0, null].forEach((heading_deg) => {
      const image = photo({ heading_deg });
      const [[south, west], [north, east]] = estimatePhotoBounds(image)!;
      const corners = photoFootprintCorners(image)!;
      const expected = [
        [west, north],
        [east, north],
        [east, south],
        [west, south],
      ];
      corners.forEach((corner, i) => {
        expect(corner[0]).toBeCloseTo(expected[i][0], 9);
        expect(corner[1]).toBeCloseTo(expected[i][1], 9);
      });
    });
  });

  it("turns the top edge toward the heading, keeping the ground size", () => {
    // 80 m × 60 m frame facing east: its top edge runs north–south on the east side.
    const image = photo({ heading_deg: 90, latitude: -7.25 });
    const [tl, tr, br, bl] = photoFootprintCorners(image)!.map((c) => offsetM(c, image));
    expect(tl[0]).toBeCloseTo(30, 6);
    expect(tl[1]).toBeCloseTo(40, 6);
    expect(tr[0]).toBeCloseTo(30, 6);
    expect(tr[1]).toBeCloseTo(-40, 6);
    expect(br[0]).toBeCloseTo(-30, 6);
    expect(bl[1]).toBeCloseTo(40, 6);
  });

  it("keeps the edge lengths for any heading", () => {
    const image = photo({ heading_deg: 37, latitude: 50 });
    const [tl, tr, br] = photoFootprintCorners(image)!.map((c) => offsetM(c, image));
    expect(Math.hypot(tr[0] - tl[0], tr[1] - tl[1])).toBeCloseTo(80, 6);
    expect(Math.hypot(br[0] - tr[0], br[1] - tr[1])).toBeCloseTo(60, 6);
  });

  it("is null without a footprint", () => {
    expect(photoFootprintCorners(photo({}, null))).toBeNull();
  });
});

describe("photo frame", () => {
  it("maps the turned footprint corners back onto the unrotated box", () => {
    const image = photo({ heading_deg: 63, latitude: -7.25 });
    const frame = photoFrame(image)!;
    const [[south, west], [north, east]] = estimatePhotoBounds(image)!;
    const boxCorners: [number, number][] = [
      [west, north],
      [east, north],
      [east, south],
      [west, south],
    ];
    const footprint = photoFootprintCorners(image)!;
    footprint.forEach((corner, i) => {
      const unrotated = toPhotoFrame(corner, frame);
      expect(unrotated[0]).toBeCloseTo(boxCorners[i][0], 9);
      expect(unrotated[1]).toBeCloseTo(boxCorners[i][1], 9);
    });
  });

  it("round-trips a point via inverse rotation and leaves north-up photos untouched", () => {
    const frame = photoFrame(photo({ heading_deg: 200, latitude: 48 }))!;
    const inverseFrame = { center: frame.center, rotationDeg: -frame.rotationDeg };
    const point: [number, number] = [100.0004, 48.0003];
    const back = toPhotoFrame(toPhotoFrame(point, frame), inverseFrame);
    expect(back[0]).toBeCloseTo(point[0], 12);
    expect(back[1]).toBeCloseTo(point[1], 12);
    const northUp = photoFrame(photo({ heading_deg: null }))!;
    expect(toPhotoFrame(point, northUp)).toEqual(point);
  });
});
