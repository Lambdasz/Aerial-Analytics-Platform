import { describe, expect, it } from "vitest";

import {
  isLonLatBounds,
  lonLatBounds,
  metersPerDegreeLon,
  METERS_PER_DEG_LAT,
  rotateLonLat,
  toLatLngBox,
} from "./geo";

describe("geo", () => {
  it("validates backend bounds", () => {
    expect(isLonLatBounds([110, -7, 110.1, -6.9])).toBe(true);
    expect(isLonLatBounds([110.1, -7, 110, -6.9])).toBe(false);
    expect(isLonLatBounds([110, -7, 110.1])).toBe(false);
    expect(isLonLatBounds([110, Number.NaN, 110.1, -6.9])).toBe(false);
    expect(lonLatBounds(null)).toBeNull();
  });

  it("converts bounds to a Leaflet box", () => {
    expect(toLatLngBox([1, 2, 3, 4])).toEqual([
      [2, 1],
      [4, 3],
    ]);
  });

  it("uses the crate's metres-per-degree, floored near the poles", () => {
    expect(metersPerDegreeLon(0)).toBe(METERS_PER_DEG_LAT);
    expect(metersPerDegreeLon(60)).toBeCloseTo(METERS_PER_DEG_LAT / 2, 6);
    expect(metersPerDegreeLon(90)).toBeGreaterThan(0);
  });

  it("turns clockwise and back, keeping full turns still", () => {
    const center: [number, number] = [110, -7];
    const north: [number, number] = [110, -6.999];
    const east = rotateLonLat(north, center, 90);
    expect(east[1]).toBeCloseTo(center[1], 12);
    expect(east[0]).toBeGreaterThan(center[0]);
    const back = rotateLonLat(east, center, -90);
    expect(back[0]).toBeCloseTo(north[0], 12);
    expect(back[1]).toBeCloseTo(north[1], 12);
    expect(rotateLonLat(north, center, 360)).toEqual(north);
  });
});
