/**
 * Pure functional helpers for Module 7 (Tree Detection & Counting).
 *
 * Handles exact tree density calculation, manual review draft transitions,
 * input validation, spatial density grid aggregation over real detections,
 * and duration formatting. Zero side effects, zero I/O.
 *
 * // REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
 * // learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
 * // https://doi.org/10.1111/2041-210X.13472 (docs/references/weinstein_2020_deepforest_python_package.pdf)
 * // REFERENCE: Gan, Wang & Iio (2023), Tree Crown Detection and Delineation in a Temperate
 * // Deciduous Forest from UAV RGB Imagery Using Deep Learning Approaches (stand tree density
 * // per hectare = (N / area_m2) * 10_000), Remote Sensing 15(3):778,
 * // https://doi.org/10.3390/rs15030778 (docs/references/gan_2023_uav_rgb_deepforest_tree_crown.pdf)
 * // REFERENCE: Zheng et al. (2023), A Review of Individual Tree Crown Detection and
 * // Delineation from Optical Remote Sensing Images, arXiv:2310.13481
 * // (docs/references/zheng_2023_itcd_optical_remote_sensing_review.pdf)
 */

import { translate } from "../../lib/i18n";
import type {
  DensityGridCell,
  DensityUnit,
  EditableTreeDetection,
  ManualTreeAddition,
  ReviewDraftState,
  SaveTreeReviewRequest,
  TreeDetectionItem,
  TreeDetectionRunDetail,
  TreeEditPatch,
} from "./types";

export const MANUAL_PREFIX = "manual-";
export const SQUARE_METERS_PER_HECTARE = 10_000;
const METERS_PER_DEGREE_LAT = 111_320;
export const DEFAULT_MANUAL_CROWN_AREA_M2 = 16.0;

/**
 * Exact Module 7 tree density formula: `treeCount / areaM2` expressed in `per_ha` or `per_m2`.
 * Returns `null` when area is not strictly positive.
 */
export function calculateTreeDensity(
  treeCount: number,
  areaM2: number,
  unit: DensityUnit,
): number | null {
  if (!Number.isFinite(treeCount) || treeCount < 0 || !Number.isFinite(areaM2) || areaM2 <= 0) {
    return null;
  }
  const perM2 = treeCount / areaM2;
  return unit === "per_ha" ? perM2 * SQUARE_METERS_PER_HECTARE : perM2;
}

/** Normalizes any stored density unit string to a valid `DensityUnit`. */
export function normalizeDensityUnit(raw: string | null | undefined): DensityUnit {
  return raw === "per_m2" ? "per_m2" : "per_ha";
}

/** Formats milliseconds into a crisp human-readable duration string. */
export function formatDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "0 ms";
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(2)} s`;
  const mins = Math.floor(ms / 60_000);
  const secs = ((ms % 60_000) / 1000).toFixed(1);
  return `${mins}m ${secs}s`;
}

/** Creates an editable draft snapshot from a loaded Module 7 run. */
export function createDraftFromDetail(detail: TreeDetectionRunDetail): ReviewDraftState {
  const items: EditableTreeDetection[] = detail.detections.map((d) => ({
    detectionId: d.detection_id,
    confidence: d.confidence,
    latitude: d.center.latitude,
    longitude: d.center.longitude,
    areaM2: d.area_m2,
    bbox: d.bbox,
    origin: d.detection_id.startsWith(MANUAL_PREFIX) ? "manual" : "model",
    status: "original",
  }));
  const existingManualCount = items.filter((item) => item.origin === "manual").length;
  return {
    items,
    densityUnit: normalizeDensityUnit(detail.statistics.density_unit),
    reviewerId: detail.review?.reviewerId ?? "analyst",
    note: detail.review?.note ?? "",
    manualSequence: existingManualCount,
  };
}

/** Validates editable fields for one tree detection; returns field -> message map. */
export function validateEditableTree(
  fields: Pick<EditableTreeDetection, "confidence" | "latitude" | "longitude" | "areaM2">,
): Record<string, string> {
  const errors: Record<string, string> = {};
  if (!Number.isFinite(fields.confidence) || fields.confidence < 0 || fields.confidence > 1) {
    errors.confidence = translate("m07.validation.confidence");
  }
  if (!Number.isFinite(fields.latitude) || fields.latitude < -90 || fields.latitude > 90) {
    errors.latitude = translate("m07.validation.latitude");
  }
  if (!Number.isFinite(fields.longitude) || fields.longitude < -180 || fields.longitude > 180) {
    errors.longitude = translate("m07.validation.longitude");
  }
  if (!Number.isFinite(fields.areaM2) || fields.areaM2 <= 0 || fields.areaM2 > 100_000) {
    errors.areaM2 = translate("m07.validation.areaM2");
  }
  return errors;
}

/** Returns a new draft with one detection updated. */
export function updateDraftDetection(
  draft: ReviewDraftState,
  detectionId: string,
  patch: Partial<Pick<EditableTreeDetection, "confidence" | "latitude" | "longitude" | "areaM2">>,
): ReviewDraftState {
  return {
    ...draft,
    items: draft.items.map((item) => {
      if (item.detectionId !== detectionId) return item;
      const nextStatus = item.status === "added" ? "added" : "edited";
      return {
        ...item,
        ...patch,
        status: nextStatus,
      };
    }),
  };
}

/** Marks an existing detection as removed (or drops an unsaved manual addition). */
export function removeDraftDetection(
  draft: ReviewDraftState,
  detectionId: string,
): ReviewDraftState {
  const target = draft.items.find((item) => item.detectionId === detectionId);
  if (!target) return draft;
  if (target.status === "added") {
    return {
      ...draft,
      items: draft.items.filter((item) => item.detectionId !== detectionId),
    };
  }
  return {
    ...draft,
    items: draft.items.map((item) =>
      item.detectionId === detectionId ? { ...item, status: "removed" } : item,
    ),
  };
}

/** Restores a previously marked-for-removal detection back to active state. */
export function restoreDraftDetection(
  draft: ReviewDraftState,
  detectionId: string,
): ReviewDraftState {
  return {
    ...draft,
    items: draft.items.map((item) =>
      item.detectionId === detectionId && item.status === "removed"
        ? { ...item, status: "original" }
        : item,
    ),
  };
}

/** Appends a new manual tree placement with a unique `manual-NNNN` identifier. */
export function addManualDraftDetection(
  draft: ReviewDraftState,
  latitude: number,
  longitude: number,
  confidence = 1.0,
  areaM2 = DEFAULT_MANUAL_CROWN_AREA_M2,
): { readonly draft: ReviewDraftState; readonly addedId: string } {
  const existingIds = new Set(draft.items.map((i) => i.detectionId));
  let seq = draft.manualSequence;
  let candidate = "";
  do {
    seq += 1;
    candidate = `${MANUAL_PREFIX}${String(seq).padStart(4, "0")}`;
  } while (existingIds.has(candidate));

  const added: EditableTreeDetection = {
    detectionId: candidate,
    confidence,
    latitude,
    longitude,
    areaM2,
    bbox: { x_min: 0, y_min: 0, x_max: 0, y_max: 0 },
    origin: "manual",
    status: "added",
  };
  return {
    draft: {
      ...draft,
      manualSequence: seq,
      items: [...draft.items, added],
    },
    addedId: candidate,
  };
}

/** Computes live summary metrics from the current draft state without mutating backend records. */
export function computeDraftMetrics(
  draft: ReviewDraftState,
  areaM2: number,
): {
  readonly activeCount: number;
  readonly removedCount: number;
  readonly editedCount: number;
  readonly addedCount: number;
  readonly manualTotal: number;
  readonly avgConfidence: number;
  readonly densityPerHa: number | null;
  readonly densityPerM2: number | null;
  readonly activeDensity: number | null;
  readonly hasUnsavedChanges: boolean;
} {
  const active = draft.items.filter((i) => i.status !== "removed");
  const removedCount = draft.items.filter((i) => i.status === "removed").length;
  const editedCount = draft.items.filter((i) => i.status === "edited").length;
  const addedCount = draft.items.filter((i) => i.status === "added").length;
  const manualTotal = active.filter((i) => i.origin === "manual").length;
  const avgConfidence =
    active.length === 0 ? 0 : active.reduce((sum, i) => sum + i.confidence, 0) / active.length;
  const densityPerHa = calculateTreeDensity(active.length, areaM2, "per_ha");
  const densityPerM2 = calculateTreeDensity(active.length, areaM2, "per_m2");
  const activeDensity = draft.densityUnit === "per_ha" ? densityPerHa : densityPerM2;

  return {
    activeCount: active.length,
    removedCount,
    editedCount,
    addedCount,
    manualTotal,
    avgConfidence,
    densityPerHa,
    densityPerM2,
    activeDensity,
    hasUnsavedChanges: removedCount > 0 || editedCount > 0 || addedCount > 0,
  };
}

/** Builds a backend `SaveTreeReviewRequest` from the current draft + loaded run detail. */
export function buildSaveReviewRequest(
  detail: TreeDetectionRunDetail,
  draft: ReviewDraftState,
): SaveTreeReviewRequest {
  const removeDetectionIds = draft.items
    .filter((i) => i.status === "removed")
    .map((i) => i.detectionId);

  const editedDetections: TreeEditPatch[] = draft.items
    .filter((i) => i.status === "edited")
    .map((i) => ({
      detectionId: i.detectionId,
      confidence: i.confidence,
      latitude: i.latitude,
      longitude: i.longitude,
      areaM2: i.areaM2,
    }));

  const manualAdditions: ManualTreeAddition[] = draft.items
    .filter((i) => i.status === "added")
    .map((i) => ({
      detectionId: i.detectionId,
      latitude: i.latitude,
      longitude: i.longitude,
      confidence: i.confidence,
      areaM2: i.areaM2,
    }));

  return {
    imageId: detail.summary.imageId,
    sessionId: detail.summary.sessionId,
    executionId: detail.summary.executionId,
    pluginOutputPath: detail.summary.pluginOutputPath ?? "",
    treePointsPath: detail.summary.treePointsPath,
    overlayPath: detail.summary.overlayPath,
    bounds: detail.bounds,
    densityUnit: draft.densityUnit,
    removeDetectionIds,
    editedDetections,
    manualAdditions,
    reviewerId: draft.reviewerId.trim(),
    note: draft.note.trim() || null,
  };
}

/**
 * Aggregates real detected tree locations into an N x N spatial density grid
 * inside the real image/detection bounding box for map density visualization.
 * Never fabricates synthetic trees or coordinates.
 */
export function buildDensityGrid(
  detections: readonly Pick<EditableTreeDetection, "latitude" | "longitude">[],
  bounds: [number, number, number, number] | null,
  gridSize = 4,
): readonly DensityGridCell[] {
  if (detections.length === 0 || gridSize < 1) return [];

  let minLon: number;
  let minLat: number;
  let maxLon: number;
  let maxLat: number;

  if (bounds && bounds[2] > bounds[0] && bounds[3] > bounds[1]) {
    [minLon, minLat, maxLon, maxLat] = bounds;
  } else {
    minLon = Math.min(...detections.map((d) => d.longitude));
    maxLon = Math.max(...detections.map((d) => d.longitude));
    minLat = Math.min(...detections.map((d) => d.latitude));
    maxLat = Math.max(...detections.map((d) => d.latitude));
    if (maxLon <= minLon || maxLat <= minLat) return [];
  }

  const stepLon = (maxLon - minLon) / gridSize;
  const stepLat = (maxLat - minLat) / gridSize;
  const midLat = (minLat + maxLat) / 2;
  const cellHeightM = stepLat * METERS_PER_DEGREE_LAT;
  const cellWidthM =
    stepLon * METERS_PER_DEGREE_LAT * Math.max(Math.cos((midLat * Math.PI) / 180), 1e-6);
  const cellAreaM2 = Math.max(cellWidthM * cellHeightM, 1e-6);

  const counts = new Array<number>(gridSize * gridSize).fill(0);
  for (const det of detections) {
    if (
      det.longitude < minLon ||
      det.longitude > maxLon ||
      det.latitude < minLat ||
      det.latitude > maxLat
    ) {
      continue;
    }
    const col = Math.min(gridSize - 1, Math.max(0, Math.floor((det.longitude - minLon) / stepLon)));
    const row = Math.min(gridSize - 1, Math.max(0, Math.floor((det.latitude - minLat) / stepLat)));
    counts[row * gridSize + col] += 1;
  }

  const maxCount = Math.max(...counts, 1);
  const cells: DensityGridCell[] = [];
  for (let row = 0; row < gridSize; row += 1) {
    for (let col = 0; col < gridSize; col += 1) {
      const count = counts[row * gridSize + col];
      if (count === 0) continue;
      const south = minLat + row * stepLat;
      const north = south + stepLat;
      const west = minLon + col * stepLon;
      const east = west + stepLon;
      const densityPerHa = (count / cellAreaM2) * SQUARE_METERS_PER_HECTARE;
      cells.push({
        id: `cell-${row}-${col}`,
        bounds: [
          [south, west],
          [north, east],
        ],
        count,
        areaM2: cellAreaM2,
        densityPerHa,
        intensity: count / maxCount,
      });
    }
  }
  return cells;
}

/** Checks whether the draft density unit differs from the saved detail statistics. */
export function hasUnitChange(detail: TreeDetectionRunDetail, draft: ReviewDraftState): boolean {
  return normalizeDensityUnit(detail.statistics.density_unit) !== draft.densityUnit;
}

/** Re-exports type guard helper for external consumers. */
export function isManualDetection(item: Pick<TreeDetectionItem, "detection_id">): boolean {
  return item.detection_id.startsWith(MANUAL_PREFIX);
}
