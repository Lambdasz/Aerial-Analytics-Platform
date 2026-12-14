/**
 * Pure logic for Spatial Result detail inspection (zero React, zero I/O).
 *
 * Uses a lazy generator (`iterGeometryCoords`) and declarative combinators
 * without imperative `for` loops.
 */

import type { LayerPayload, SpatialGeometry, SpatialResult } from "../types/map";
import type { FieldDef } from "../types/spatialResult";
import {
  STANDARD_FIELD_DICTIONARY,
  formatFieldValue,
  humanizeKey,
  inferFieldKind,
  inferMetricUnit,
  resolveDisplayFields,
  resolveFeaturePhoto,
  resolveImageSrc,
} from "./fieldResolution";
import { isReservedKey } from "./fieldValidation";
import { translate } from "../../../lib/i18n";

export { inferMetricUnit };

interface SpatialLayerContext {
  aoiName: string | null;
  aoiId: string | null;
  executionId: string | null;
}

interface MetricDisplayEntry {
  key: string;
  label: string;
  formattedValue: string;
  unit: string | null;
}

interface ResolvedDetailFields {
  fields: FieldDef[];
  hiddenCount: number;
  allFieldsCount: number;
}

interface LayerSpatialBounds {
  minLat: number;
  minLon: number;
  maxLat: number;
  maxLon: number;
  center: [number, number];
  /** Leaflet bounds format `[[south, west], [north, east]]`. */
  leafletBounds: [[number, number], [number, number]];
}

interface FeatureFocusTarget {
  center: [number, number];
  bounds?: [[number, number], [number, number]];
}

function normalizeNonEmpty(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

/**
 * Extracts analysis origin context (`aoi_name`, `aoi_id`, `plugin_execution_id`)
 * from flattened `sp_result.extra` fields.
 */
export function extractLayerContext(detail: LayerPayload): SpatialLayerContext {
  return {
    aoiName: normalizeNonEmpty(detail.aoi_name),
    aoiId: normalizeNonEmpty(detail.aoi_id),
    executionId: normalizeNonEmpty(detail.plugin_execution_id),
  };
}

/**
 * Dynamically maps all non-null scalar metrics in `detail.metrics`
 * across all 5 plugins without hardcoding specific fields.
 */
export function extractLayerMetrics(detail: LayerPayload): MetricDisplayEntry[] {
  const rawMetrics = detail.metrics;
  if (!rawMetrics || typeof rawMetrics !== "object" || Array.isArray(rawMetrics)) {
    return [];
  }

  return Object.entries(rawMetrics)
    .filter(([, value]) => {
      if (value === null || value === undefined) return false;
      if (typeof value === "string") return value.trim().length > 0;
      return typeof value === "number" || typeof value === "boolean";
    })
    .map(([key, value]) => {
      const dict = STANDARD_FIELD_DICTIONARY[key.toLowerCase()];
      const label = dict ? translate(dict.labelKey) : humanizeKey(key);
      const unit = dict ? dict.unit : inferMetricUnit(key);
      const kind = dict ? dict.kind : inferFieldKind(value);
      const formattedValue = formatFieldValue(value, unit, kind);
      return { key, label, formattedValue, unit };
    });
}

/**
 * Safe image URL resolution for the Detail modal:
 * 1. Feature-specific photo (`feature.image_url` / `properties.image_url` / `photo_url` / `thumbnail_url` / `image`)
 * 2. Layer photo (`display_preference.image_url`, including `ImageOverlay.image_url`)
 * 3. `null` when no valid photo exists (UI omits the image block).
 */
export function resolveDetailImageUrl(
  detail: LayerPayload,
  feature: SpatialResult | null,
  storageRoot?: string | null,
): string | null {
  const layerImageUrl =
    detail.display_preference && "image_url" in detail.display_preference
      ? (detail.display_preference.image_url ?? null)
      : null;

  if (feature) {
    const props = feature.properties || {};
    const rawFeatureUrl =
      feature.image_url ??
      props.image_url ??
      props.photo_url ??
      props.thumbnail_url ??
      props.image ??
      null;

    return resolveFeaturePhoto(
      typeof rawFeatureUrl === "string" ? rawFeatureUrl : null,
      layerImageUrl,
      storageRoot,
    );
  }

  return resolveImageSrc(layerImageUrl, storageRoot);
}

/**
 * Resolves the list of feature attribute fields along with the count of hidden fields.
 */
export function resolveDetailFields(
  detail: LayerPayload,
  includeHidden: boolean,
): ResolvedDetailFields {
  const savedFields = detail.display_preference?.fields ?? null;
  const allProps = (detail.spatial_results || []).map((f) => f.properties || {});
  const allFields = resolveDisplayFields(savedFields, allProps);
  const visibleFields = allFields.filter((f) => f.visible !== false);
  const hiddenCount = allFields.length - visibleFields.length;

  return {
    fields: includeHidden ? allFields : visibleFields,
    hiddenCount,
    allFieldsCount: allFields.length,
  };
}

/**
 * Returns `true` if at least one feature has a populated non-reserved property.
 * Raster layers (`ImageOverlay`) with `properties: {}` return `false`.
 */
export function hasMeaningfulFeatureProperties(detail: LayerPayload): boolean {
  const savedCustom = (detail.display_preference?.fields ?? []).some((f) => f.custom);
  if (savedCustom) return true;

  return (detail.spatial_results || []).some((feat) => {
    const props = feat.properties;
    if (!props || typeof props !== "object") return false;
    return Object.entries(props).some(([key, val]) => {
      if (isReservedKey(key)) return false;
      if (val === null || val === undefined) return false;
      if (typeof val === "string") return val.trim().length > 0;
      return true;
    });
  });
}

/**
 * Lazy generator that streams `[lon, lat]` coordinates from `SpatialGeometry`
 * without allocating a full intermediate array and with O(1) call-stack depth.
 */
export function* iterGeometryCoords(geometry: SpatialGeometry): Generator<[number, number]> {
  if (geometry.type === "Point") {
    const [lon, lat] = geometry.coordinates;
    if (Number.isFinite(lon) && Number.isFinite(lat)) {
      yield [lon, lat];
    }
    return;
  }

  // Technical reason for `while`: this generator is the lazy streaming primitive for
  // arbitrary-depth GeoJSON coordinate arrays, yielding one `[lon, lat]` at a time in O(1)
  // call-stack depth without eagerly materializing an intermediate array or risking stack overflow.
  const stack: Iterator<unknown>[] = [geometry.coordinates.values()];
  while (stack.length > 0) {
    const current = stack[stack.length - 1];
    const step = current.next();
    if (step.done) {
      stack.pop();
      continue;
    }

    const item = step.value;
    if (
      Array.isArray(item) &&
      item.length >= 2 &&
      typeof item[0] === "number" &&
      typeof item[1] === "number"
    ) {
      if (Number.isFinite(item[0]) && Number.isFinite(item[1])) {
        yield [item[0], item[1]];
      }
    } else if (Array.isArray(item)) {
      stack.push(item.values());
    }
  }
}

interface BboxAccumulator {
  minLat: number;
  minLon: number;
  maxLat: number;
  maxLon: number;
  count: number;
}

const EMPTY_BBOX: BboxAccumulator = {
  minLat: Infinity,
  minLon: Infinity,
  maxLat: -Infinity,
  maxLon: -Infinity,
  count: 0,
};

function accumulateCoord(acc: BboxAccumulator, [lon, lat]: [number, number]): BboxAccumulator {
  return {
    minLat: Math.min(acc.minLat, lat),
    minLon: Math.min(acc.minLon, lon),
    maxLat: Math.max(acc.maxLat, lat),
    maxLon: Math.max(acc.maxLon, lon),
    count: acc.count + 1,
  };
}

/**
 * Reduces an `Iterator<T>` 100% lazily (O(1) memory, without an eager `Array.from()`).
 */
function foldLazyIterator<T, A>(iterator: Iterator<T>, initial: A, fn: (acc: A, value: T) => A): A {
  // Technical reason for `let` and `while`: JavaScript/V8 lacks Tail-Call Optimization (TCO),
  // so pure recursion over polygons with >10,000 vertices triggers a stack overflow, while
  // eager `Array.from()` breaks O(1) lazy streaming. Isolating the loop inside this single
  // fold combinator keeps all domain functions immutable and lazy.
  let acc = initial;
  let step = iterator.next();
  while (!step.done) {
    acc = fn(acc, step.value);
    step = iterator.next();
  }
  return acc;
}

function reduceGeometryBbox(acc: BboxAccumulator, geometry: SpatialGeometry): BboxAccumulator {
  return foldLazyIterator(iterGeometryCoords(geometry), acc, accumulateCoord);
}

function finalizeBounds(acc: BboxAccumulator): LayerSpatialBounds | null {
  if (acc.count === 0) return null;
  const centerLat = (acc.minLat + acc.maxLat) / 2;
  const centerLon = (acc.minLon + acc.maxLon) / 2;
  return {
    minLat: acc.minLat,
    minLon: acc.minLon,
    maxLat: acc.maxLat,
    maxLon: acc.maxLon,
    center: [centerLat, centerLon],
    leafletBounds: [
      [acc.minLat, acc.minLon],
      [acc.maxLat, acc.maxLon],
    ],
  };
}

/**
 * Lazily computes the WGS84 bounding box and center point of a layer.
 */
export function computeLayerSpatialBounds(detail: LayerPayload): LayerSpatialBounds | null {
  if (
    detail.display_preference &&
    detail.display_preference.type === "image_overlay" &&
    Array.isArray(detail.display_preference.bounds) &&
    detail.display_preference.bounds.length === 2
  ) {
    const [[latA, lonA], [latB, lonB]] = detail.display_preference.bounds;
    if ([latA, lonA, latB, lonB].every(Number.isFinite)) {
      const minLat = Math.min(latA, latB);
      const maxLat = Math.max(latA, latB);
      const minLon = Math.min(lonA, lonB);
      const maxLon = Math.max(lonA, lonB);
      return {
        minLat,
        minLon,
        maxLat,
        maxLon,
        center: [(minLat + maxLat) / 2, (minLon + maxLon) / 2],
        leafletBounds: [
          [minLat, minLon],
          [maxLat, maxLon],
        ],
      };
    }
  }

  const acc = (detail.spatial_results || []).reduce(
    (state, feat) => reduceGeometryBbox(state, feat.geometry),
    EMPTY_BBOX,
  );
  return finalizeBounds(acc);
}

/**
 * Computes the map camera focus target for a single feature.
 */
export function computeFeatureFocusTarget(feature: SpatialResult): FeatureFocusTarget | null {
  const acc = reduceGeometryBbox(EMPTY_BBOX, feature.geometry);
  const resolved = finalizeBounds(acc);
  if (!resolved) return null;

  if (
    acc.count === 1 ||
    (resolved.minLat === resolved.maxLat && resolved.minLon === resolved.maxLon)
  ) {
    return { center: resolved.center };
  }

  return {
    center: resolved.center,
    bounds: resolved.leafletBounds,
  };
}
