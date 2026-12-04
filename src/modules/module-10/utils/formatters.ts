import { Intent } from "@blueprintjs/core";

import type {
  ImageObservation,
  MagnitudeDirection,
  MagnitudeLevel,
  ObservationSkipReason,
  SpatialComparability,
  TreeCountDirection,
} from "../types/temporal";

export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function openPlatformModule(moduleId: string): void {
  window.dispatchEvent(new CustomEvent("open-module", { detail: { moduleId } }));
}

export const LEVEL_INTENT: Record<MagnitudeLevel, Intent> = {
  rendah: Intent.SUCCESS,
  sedang: Intent.WARNING,
  tinggi: Intent.DANGER,
};

export const LEVEL_LABEL: Record<MagnitudeLevel, string> = {
  rendah: "Low",
  sedang: "Medium",
  tinggi: "High",
};

export const DIRECTION_LABEL: Record<MagnitudeDirection, string> = {
  meningkat: "Increase",
  menurun: "Decrease",
  tetap: "Stable",
};

export const TREE_DIRECTION_LABEL: Record<TreeCountDirection, string> = {
  bertambah: "Gain",
  berkurang: "Loss",
  tetap: "Unchanged",
};

export function formatSignedPp(value: number, digits = 2): string {
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(digits)} pp`;
}

export function formatTreeDelta(delta: number): string {
  const prefix = delta > 0 ? "+" : "";
  return `${prefix}${delta} trees`;
}

export function formatDensityUnit(unit: string): string {
  if (unit === "per_ha") return "trees/ha";
  if (unit === "per_m2") return "trees/m²";
  return unit;
}

export function formatDensityDelta(delta: number, unit: string): string {
  const prefix = delta > 0 ? "+" : "";
  return `${prefix}${delta.toFixed(2)} ${formatDensityUnit(unit)}`;
}

export function formatDateLabel(isoOrDate: string): string {
  const raw = isoOrDate.slice(0, 10);
  const parsed = new Date(`${raw}T00:00:00`);
  if (Number.isNaN(parsed.getTime())) return raw;
  return parsed.toLocaleDateString("en-US", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

export function formatCaptureMeta(obs: ImageObservation): string {
  const parts: string[] = [];
  if (obs.capturedAt.length >= 16) {
    parts.push(obs.capturedAt.slice(11, 16));
  }
  if (obs.latitude !== null && obs.longitude !== null) {
    parts.push(`${obs.latitude.toFixed(5)}, ${obs.longitude.toFixed(5)}`);
  }
  if (obs.altitudeM !== null) {
    parts.push(`${obs.altitudeM.toFixed(0)} m`);
  }
  if (obs.width !== null && obs.height !== null) {
    parts.push(`${obs.width}×${obs.height}`);
  }
  return parts.join(" · ") || "Metadata recorded";
}

export function formatSourceBadge(source: string): string {
  if (source.startsWith("plugin:")) {
    return "Vegetation Plugin";
  }
  if (source.startsWith("indicator:")) {
    return "Plot Indicator";
  }
  return "ExG Canopy Index";
}

export function skipReasonText(reason: ObservationSkipReason): string {
  return reason === "missing_capture_time"
    ? "missing EXIF capture timestamp"
    : "marked not ready for analysis";
}

export function comparabilityBadge(status: SpatialComparability): {
  label: string;
  intent: Intent;
} {
  if (status.status === "comparable") {
    return {
      label: `Co-located (${status.distanceM.toFixed(0)} m offset)`,
      intent: Intent.SUCCESS,
    };
  }
  if (status.status === "disjoint") {
    return {
      label: `Offset ${(status.distanceM / 1000).toFixed(2)} km`,
      intent: Intent.WARNING,
    };
  }
  return {
    label: "GPS overlap unverified",
    intent: Intent.NONE,
  };
}

/** Estimates a ground bounding box for an aerial frame from GPS, altitude, and pixel size. */
export function estimateObservationBounds(
  obs: ImageObservation | null,
): [[number, number], [number, number]] | null {
  if (
    !obs ||
    obs.latitude === null ||
    obs.longitude === null ||
    obs.altitudeM === null ||
    obs.altitudeM <= 0
  ) {
    return null;
  }
  const widthM = 2 * obs.altitudeM * Math.tan(((60 / 2) * Math.PI) / 180);
  const aspect = obs.width && obs.height && obs.width > 0 ? obs.height / obs.width : 0.75;
  const heightM = widthM * aspect;
  const dLat = heightM / 111_320;
  const dLon = widthM / (111_320 * Math.cos((obs.latitude * Math.PI) / 180));
  return [
    [obs.latitude - dLat / 2, obs.longitude - dLon / 2],
    [obs.latitude + dLat / 2, obs.longitude + dLon / 2],
  ];
}
