import { describe, expect, it } from "vitest";
import {
  classifyGsdWarning,
  formatGsdCmPerPx,
  summarizeSessionGsdWarnings,
} from "./photoGsdNotice";

describe("photoGsdNotice", () => {
  it("flags only fallback gsd_source values", () => {
    expect(classifyGsdWarning("gps_altitude_msl")).toBe("gps_altitude_msl");
    expect(classifyGsdWarning("hfov_assumed")).toBe("hfov_assumed");
    expect(classifyGsdWarning("focal_35mm")).toBeNull();
    expect(classifyGsdWarning("unavailable")).toBeNull();
    expect(classifyGsdWarning(null)).toBeNull();
    expect(classifyGsdWarning(undefined)).toBeNull();
  });

  it("summarizes MSL and assumed-HFOV counts across session markers", () => {
    const summary = summarizeSessionGsdWarnings([
      { gsd_source: "focal_35mm" },
      { gsd_source: "gps_altitude_msl" },
      { gsd_source: "gps_altitude_msl" },
      { gsd_source: "hfov_assumed" },
      { gsd_source: null },
    ]);
    expect(summary).toEqual({ mslCount: 2, hfovCount: 1, totalFlagged: 3 });
  });

  it("formats positive GSD values in cm/px and rejects invalid inputs", () => {
    expect(formatGsdCmPerPx(0.0254)).toBe("2.54 cm/px");
    expect(formatGsdCmPerPx(0.145)).toBe("14.5 cm/px");
    expect(formatGsdCmPerPx(0)).toBeNull();
    expect(formatGsdCmPerPx(-0.01)).toBeNull();
    expect(formatGsdCmPerPx(null)).toBeNull();
  });
});
