import { Intent } from "@blueprintjs/core";

import { getLocale, INTL_TAG, translate, type MessageKey } from "../../../lib/i18n";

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

/** Message keys; render with `t(LEVEL_LABEL[level])`. */
export const LEVEL_LABEL: Record<MagnitudeLevel, MessageKey> = {
  rendah: "m10.level.low",
  sedang: "m10.level.medium",
  tinggi: "m10.level.high",
};

export const DIRECTION_LABEL: Record<MagnitudeDirection, MessageKey> = {
  meningkat: "m10.direction.increase",
  menurun: "m10.direction.decrease",
  tetap: "m10.direction.stable",
};

export const TREE_DIRECTION_LABEL: Record<TreeCountDirection, MessageKey> = {
  bertambah: "m10.tree.gain",
  berkurang: "m10.tree.loss",
  tetap: "m10.tree.unchanged",
};

export function formatSignedPp(value: number, digits = 2): string {
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(digits)} pp`;
}

export function formatTreeDelta(delta: number): string {
  const prefix = delta > 0 ? "+" : "";
  return translate("m10.fmt.treeDelta", { count: delta, value: `${prefix}${delta}` });
}

export function formatDensityUnit(unit: string): string {
  if (unit === "per_ha") return translate("m10.fmt.perHa");
  if (unit === "per_m2") return translate("m10.fmt.perM2");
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
  return parsed.toLocaleDateString(INTL_TAG[getLocale()], {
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
  return parts.join(" · ") || translate("m10.fmt.metadataRecorded");
}

export function formatSourceBadge(source: string): string {
  if (source.startsWith("plugin:")) {
    return translate("m10.source.plugin");
  }
  if (source.startsWith("indicator:")) {
    return translate("m10.source.indicator");
  }
  return translate("m10.source.exg");
}

export function skipReasonText(reason: ObservationSkipReason): string {
  return reason === "missing_capture_time"
    ? translate("m10.skip.noTimestamp")
    : translate("m10.skip.notReady");
}

export function comparabilityBadge(status: SpatialComparability): {
  label: string;
  intent: Intent;
} {
  if (status.status === "comparable") {
    return {
      label: translate("m10.cmp.colocated", { m: status.distanceM.toFixed(0) }),
      intent: Intent.SUCCESS,
    };
  }
  if (status.status === "disjoint") {
    return {
      label: translate("m10.cmp.offset", { km: (status.distanceM / 1000).toFixed(2) }),
      intent: Intent.WARNING,
    };
  }
  return {
    label: translate("m10.cmp.unverified"),
    intent: Intent.NONE,
  };
}

/** Estimates a ground bounding box for an aerial frame from GPS, altitude, and pixel size. */
export function estimateObservationBounds(
  obs: ImageObservation | null,
): [[number, number], [number, number]] | null {
  if (!obs || obs.latitude === null || obs.longitude === null) return null;
  const hasPixels = !!obs.width && !!obs.height && obs.width > 0;
  const gsd = obs.gsdM;
  let widthM: number;
  if (typeof gsd === "number" && gsd > 0 && hasPixels) {
    // Same scale Module 1 stored and the plugins used.
    widthM = obs.width! * gsd;
  } else {
    if (obs.altitudeM === null || obs.altitudeM <= 0) return null;
    widthM = 2 * obs.altitudeM * Math.tan(((60 / 2) * Math.PI) / 180);
  }
  const aspect = hasPixels ? obs.height! / obs.width! : 0.75;
  const heightM = widthM * aspect;
  const dLat = heightM / 111_320;
  const dLon = widthM / (111_320 * Math.cos((obs.latitude * Math.PI) / 180));
  return [
    [obs.latitude - dLat / 2, obs.longitude - dLon / 2],
    [obs.latitude + dLat / 2, obs.longitude + dLon / 2],
  ];
}
