import { describe, expect, it } from "vitest";

import type { DroneImageMetadata } from "../types/marker";
import {
  estimatePhotoBounds,
  fromPhotoFrame,
  photoFootprintCorners,
  photoFrame,
  photoRotationDeg,
  toPhotoFrame,
} from "./photoFootprint";

const METERS_PER_DEG_LAT = 111_320;

function photo(overrides: Partial<DroneImageMetadata>): DroneImageMetadata {
  return {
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
}

describe("estimatePhotoBounds", () => {
  it("uses the stored GSD when present", () => {
    const bounds = estimatePhotoBounds(photo({ gsd_m: 0.02 }))!;
    const heightM = (bounds[1][0] - bounds[0][0]) * METERS_PER_DEG_LAT;
    const widthM = (bounds[1][1] - bounds[0][1]) * METERS_PER_DEG_LAT;
    expect(widthM).toBeCloseTo(4000 * 0.02, 6);
    expect(heightM).toBeCloseTo(3000 * 0.02, 6);
  });

  it("needs no altitude when the GSD is known", () => {
    expect(estimatePhotoBounds(photo({ gsd_m: 0.02, altitude_agl: 0 }))).not.toBeNull();
  });

  it("falls back to the assumed field of view without a GSD", () => {
    const bounds = estimatePhotoBounds(photo({ gsd_m: null }))!;
    const widthM = (bounds[1][1] - bounds[0][1]) * METERS_PER_DEG_LAT;
    expect(widthM).toBeCloseTo(2 * 100 * Math.tan(Math.PI / 6), 6);
    expect(estimatePhotoBounds(photo({ gsd_m: null, altitude_agl: 0 }))).toBeNull();
  });
});

/** Corner offset from the photo centre in metres, as [east, north]. */
function offsetM(corner: [number, number], image: DroneImageMetadata): [number, number] {
  const cosLat = Math.cos((image.latitude * Math.PI) / 180);
  return [
    (corner[0] - image.longitude) * METERS_PER_DEG_LAT * cosLat,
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
    for (const heading_deg of [0, null]) {
      const image = photo({ gsd_m: 0.02, heading_deg });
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
    }
  });

  it("turns the top edge toward the heading, keeping the ground size", () => {
    // 80 m × 60 m frame facing east: its top edge runs north–south on the east side.
    const image = photo({ gsd_m: 0.02, heading_deg: 90, latitude: -7.25 });
    const [tl, tr, br, bl] = photoFootprintCorners(image)!.map((c) => offsetM(c, image));
    expect(tl[0]).toBeCloseTo(30, 6);
    expect(tl[1]).toBeCloseTo(40, 6);
    expect(tr[0]).toBeCloseTo(30, 6);
    expect(tr[1]).toBeCloseTo(-40, 6);
    expect(br[0]).toBeCloseTo(-30, 6);
    expect(bl[1]).toBeCloseTo(40, 6);
  });

  it("keeps the edge lengths for any heading", () => {
    const image = photo({ gsd_m: 0.02, heading_deg: 37, latitude: 50 });
    const [tl, tr, br] = photoFootprintCorners(image)!.map((c) => offsetM(c, image));
    expect(Math.hypot(tr[0] - tl[0], tr[1] - tl[1])).toBeCloseTo(80, 6);
    expect(Math.hypot(br[0] - tr[0], br[1] - tr[1])).toBeCloseTo(60, 6);
  });

  it("is null without a footprint", () => {
    expect(photoFootprintCorners(photo({ gsd_m: null, altitude_agl: 0 }))).toBeNull();
  });
});

describe("photo frame", () => {
  it("maps the unrotated box corners onto the turned footprint", () => {
    const image = photo({ gsd_m: 0.02, heading_deg: 63, latitude: -7.25 });
    const frame = photoFrame(image)!;
    const [[south, west], [north, east]] = estimatePhotoBounds(image)!;
    const boxCorners: [number, number][] = [
      [west, north],
      [east, north],
      [east, south],
      [west, south],
    ];
    const footprint = photoFootprintCorners(image)!;
    boxCorners.forEach((corner, i) => {
      const moved = fromPhotoFrame(corner, frame);
      expect(moved[0]).toBeCloseTo(footprint[i][0], 9);
      expect(moved[1]).toBeCloseTo(footprint[i][1], 9);
    });
  });

  it("round-trips a point and leaves north-up photos untouched", () => {
    const frame = photoFrame(photo({ heading_deg: 200, latitude: 48 }))!;
    const point: [number, number] = [100.0004, 48.0003];
    const back = fromPhotoFrame(toPhotoFrame(point, frame), frame);
    expect(back[0]).toBeCloseTo(point[0], 12);
    expect(back[1]).toBeCloseTo(point[1], 12);
    const northUp = photoFrame(photo({ heading_deg: null }))!;
    expect(toPhotoFrame(point, northUp)).toEqual(point);
  });
});
