import type { DroneImageMetadata } from "../types/marker";

/** Fallback GSD sources that warrant an explicit accuracy warning in Map Explorer. */
export type GsdWarningKind = "gps_altitude_msl" | "hfov_assumed";

export interface SessionGsdWarningSummary {
  mslCount: number;
  hfovCount: number;
  totalFlagged: number;
}

/**
 * Classifies Module 1's `gsd_source` token into a warning kind when the GSD
 * relied on an inaccurate fallback (`gps_altitude_msl` or `hfov_assumed`). Pure.
 */
export function classifyGsdWarning(gsdSource: string | null | undefined): GsdWarningKind | null {
  if (gsdSource === "gps_altitude_msl") return "gps_altitude_msl";
  if (gsdSource === "hfov_assumed") return "hfov_assumed";
  return null;
}

/**
 * Counts how many photos in a collection rely on fallback GSD sources
 * (`gps_altitude_msl` or `hfov_assumed`). Pure.
 */
export function summarizeSessionGsdWarnings(
  markers: ReadonlyArray<Pick<DroneImageMetadata, "gsd_source">>,
): SessionGsdWarningSummary {
  return markers.reduce<SessionGsdWarningSummary>(
    (acc, marker) => {
      const kind = classifyGsdWarning(marker.gsd_source);
      if (kind === "gps_altitude_msl") {
        return { ...acc, mslCount: acc.mslCount + 1, totalFlagged: acc.totalFlagged + 1 };
      }
      if (kind === "hfov_assumed") {
        return { ...acc, hfovCount: acc.hfovCount + 1, totalFlagged: acc.totalFlagged + 1 };
      }
      return acc;
    },
    { mslCount: 0, hfovCount: 0, totalFlagged: 0 },
  );
}

/** Formats a positive GSD value in meters/pixel as centimeters/pixel, or null if absent. Pure. */
export function formatGsdCmPerPx(gsdM: number | null | undefined): string | null {
  if (typeof gsdM !== "number" || !Number.isFinite(gsdM) || gsdM <= 0) return null;
  const cm = gsdM * 100;
  return `${cm >= 10 ? cm.toFixed(1) : cm.toFixed(2)} cm/px`;
}
