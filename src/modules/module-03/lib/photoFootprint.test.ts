import { describe, expect, it } from "vitest";

import type { DroneImageMetadata } from "../types/marker";
import { estimatePhotoBounds } from "./photoFootprint";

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
