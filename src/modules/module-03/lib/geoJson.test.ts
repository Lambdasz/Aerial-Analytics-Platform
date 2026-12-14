import { describe, expect, it } from "vitest";

import {
  calculateGeodesicAreaMeters,
  calculateLineLengthMeters,
  isPointInPolygon,
  latLngsToLineString,
} from "./geoJson";

describe("latLngsToLineString", () => {
  it("converts Leaflet LatLng objects and [lat, lng] tuples into GeoJSON [lng, lat] coordinates", () => {
    const converted = latLngsToLineString([
      { lat: -1.22, lng: 116.85 },
      [-1.23, 116.86],
      null,
      "invalid",
      { lat: -1.24, lng: 116.87 },
    ]);
    expect(converted).toEqual([
      [116.85, -1.22],
      [116.86, -1.23],
      [116.87, -1.24],
    ]);
  });

  it("unwraps nested polyline arrays and returns [] for empty input", () => {
    expect(
      latLngsToLineString([
        [
          { lat: -6.2, lng: 106.8 },
          { lat: -6.21, lng: 106.81 },
        ],
      ]),
    ).toEqual([
      [106.8, -6.2],
      [106.81, -6.21],
    ]);
    expect(latLngsToLineString([])).toEqual([]);
    expect(latLngsToLineString(null)).toEqual([]);
  });
});

describe("calculateLineLengthMeters", () => {
  it("computes approximate Haversine length across multi-segment lines", () => {
    // ~1 degree along equator is ~111,195 m
    const len = calculateLineLengthMeters([
      [100, 0],
      [100.5, 0],
      [101, 0],
    ]);
    expect(len).toBeGreaterThan(110_500);
    expect(len).toBeLessThan(112_000);
    expect(calculateLineLengthMeters([[100, 0]])).toBe(0);
  });
});

describe("calculateGeodesicAreaMeters", () => {
  it("computes local equirectangular area for a closed square ring", () => {
    // 0.001 deg × 0.001 deg at equator ≈ 111.139 m × 111.139 m ≈ 12,352 m²
    const square: [number, number][] = [
      [100, 0],
      [100.001, 0],
      [100.001, 0.001],
      [100, 0.001],
      [100, 0],
    ];
    expect(calculateGeodesicAreaMeters(square)).toBeCloseTo(111.139 * 111.139, 0);
    expect(
      calculateGeodesicAreaMeters([
        [100, 0],
        [100.001, 0],
      ]),
    ).toBe(0);
  });
});

describe("isPointInPolygon", () => {
  const outer: [number, number][] = [
    [0, 0],
    [10, 0],
    [10, 10],
    [0, 10],
    [0, 0],
  ];
  const hole: [number, number][] = [
    [3, 3],
    [7, 3],
    [7, 7],
    [3, 7],
    [3, 3],
  ];

  it("detects interior and exterior points accurately", () => {
    expect(isPointInPolygon([1, 1], [outer])).toBe(true);
    expect(isPointInPolygon([15, 5], [outer])).toBe(false);
  });

  it("excludes points inside polygon holes", () => {
    expect(isPointInPolygon([5, 5], [outer, hole])).toBe(false);
    expect(isPointInPolygon([1, 1], [outer, hole])).toBe(true);
  });
});
