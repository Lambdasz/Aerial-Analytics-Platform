import { describe, expect, it } from "vitest";

import {
  estimateObservationBounds,
  formatDateLabel,
  formatDensityDelta,
  formatSignedPp,
  formatTreeDelta,
} from "../utils/formatters";
import type { ImageObservation } from "../types/temporal";

describe("module-10 formatters", () => {
  it("formats signed percentage points cleanly", () => {
    expect(formatSignedPp(12.345)).toBe("+12.35 pp");
    expect(formatSignedPp(-4.5)).toBe("-4.50 pp");
    expect(formatSignedPp(0)).toBe("0.00 pp");
  });

  it("formats tree count and density deltas without pp confusion", () => {
    expect(formatTreeDelta(15)).toBe("+15 trees");
    expect(formatTreeDelta(-8)).toBe("-8 trees");
    expect(formatTreeDelta(0)).toBe("0 trees");

    expect(formatDensityDelta(12.5, "per_ha")).toBe("+12.50 trees/ha");
    expect(formatDensityDelta(-0.02, "per_m2")).toBe("-0.02 trees/m²");
  });

  it("formats ISO dates and draws the backend footprint as a Leaflet box", () => {
    expect(formatDateLabel("2026-03-15T10:20:00")).toContain("2026");

    const geoObs: ImageObservation = {
      imageId: "img-1",
      filePath: "/aerial/img1.jpg",
      capturedAt: "2026-03-15T10:20:00",
      latitude: -1.15,
      longitude: 116.86,
      altitudeM: 120,
      width: 4000,
      height: 3000,
      footprintBounds: [116.859, -1.1505, 116.861, -1.1495],
    };
    expect(estimateObservationBounds(geoObs)).toEqual([
      [-1.1505, 116.859],
      [-1.1495, 116.861],
    ]);

    // Without a position the backend sends no footprint.
    const noGps: ImageObservation = { ...geoObs, latitude: null, footprintBounds: null };
    expect(estimateObservationBounds(noGps)).toBeNull();
    expect(estimateObservationBounds(null)).toBeNull();
  });
});
