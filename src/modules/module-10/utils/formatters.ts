import { Intent } from "@blueprintjs/core";
import { lonLatBounds, toLatLngBox } from "../../../lib/geo";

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
  return `${prefix}${value.toFixed(digits)}%`;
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
    const pluginId = source.slice("plugin:".length);
    return pluginId
      ? `${translate("m10.source.plugin")} (${pluginId})`
      : translate("m10.source.plugin");
  }
  if (source.startsWith("indicator:")) {
    return translate("m10.source.indicator");
  }
  return translate("m10.source.exg");
}

export function formatMaskSource(source: string): string {
  if (source.startsWith("plugin-mask:")) {
    const rest = source.slice("plugin-mask:".length);
    const sep = rest.indexOf(":");
    const pluginId = sep > 0 ? rest.slice(0, sep) : "";
    return pluginId
      ? `${translate("m10.sp.maskPlugin")} (${pluginId})`
      : translate("m10.sp.maskPlugin");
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

/**
 * The frame's north-up ground box as Leaflet `[[south, west], [north, east]]`:
 * the footprint the backend derived (`aap_geo::photo_bounds`), the same box
 * Module 10's spatial change analysis uses. Null without one.
 */
export function estimateObservationBounds(
  obs: ImageObservation | null,
): [[number, number], [number, number]] | null {
  const bounds = lonLatBounds(obs?.footprintBounds);
  return bounds ? toLatLngBox(bounds) : null;
}
