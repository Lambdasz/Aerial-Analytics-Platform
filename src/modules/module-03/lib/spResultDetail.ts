/**
 * Pure logic untuk inspeksi detail Spatial Result (zero React, zero I/O).
 *
 * Menggunakan lazy generator (`iterGeometryCoords`) dan combinator deklaratif
 * tanpa loop `for` imperatif.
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

export interface SpatialLayerContext {
  aoiName: string | null;
  aoiId: string | null;
  executionId: string | null;
}

export interface MetricDisplayEntry {
  key: string;
  label: string;
  formattedValue: string;
  unit: string | null;
}

export interface ResolvedDetailFields {
  fields: FieldDef[];
  hiddenCount: number;
  allFieldsCount: number;
}

export interface LayerSpatialBounds {
  minLat: number;
  minLon: number;
  maxLat: number;
  maxLon: number;
  center: [number, number];
  /** Format Leaflet `[[south, west], [north, east]]`. */
  leafletBounds: [[number, number], [number, number]];
}

export interface FeatureFocusTarget {
  center: [number, number];
  bounds?: [[number, number], [number, number]];
}

function normalizeNonEmpty(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

/**
 * Mengekstrak konteks asal analisis (`aoi_name`, `aoi_id`, `plugin_execution_id`)
 * dari field flattened `sp_result.extra`.
 */
export function extractLayerContext(detail: LayerPayload): SpatialLayerContext {
  return {
    aoiName: normalizeNonEmpty(detail.aoi_name),
    aoiId: normalizeNonEmpty(detail.aoi_id),
    executionId: normalizeNonEmpty(detail.plugin_execution_id),
  };
}

/**
 * Memetakan seluruh metrik skalar non-null di `detail.metrics` secara dinamis
 * untuk ke-5 plugin tanpa hardcode field spesifik.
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
 * Resolusi URL gambar aman untuk modal Detail:
 * 1. Foto spesifik fitur (`feature.image_url` / `properties.image_url` / `photo_url` / `thumbnail_url` / `image`)
 * 2. Foto layer (`display_preference.image_url`, termasuk `ImageOverlay.image_url`)
 * 3. `null` apabila tidak ada foto valid (UI tidak merender blok gambar).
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
 * Menyelesaikan daftar field atribut fitur beserta hitungan field tersembunyi.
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
 * Mengembalikan `true` jika minimal satu fitur memiliki properti non-reserved yang terisi.
 * Layer raster (`ImageOverlay`) dengan `properties: {}` mengembalikan `false`.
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
 * Lazy generator yang mengalirkan koordinat `[lon, lat]` dari `SpatialGeometry`
 * tanpa mengalokasikan array perantara penuh dan dengan kedalaman stack O(1).
 */
export function* iterGeometryCoords(geometry: SpatialGeometry): Generator<[number, number]> {
  if (geometry.type === "Point") {
    const [lon, lat] = geometry.coordinates;
    if (Number.isFinite(lon) && Number.isFinite(lat)) {
      yield [lon, lat];
    }
    return;
  }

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
 * Mereduksi `Iterator<T>` secara 100% lazy (O(1) memori, tanpa `Array.from()` yang eager).
 */
function foldLazyIterator<T, A>(iterator: Iterator<T>, initial: A, fn: (acc: A, value: T) => A): A {
  // Alasan teknis `let` mutable: JavaScript/V8 tidak memiliki Tail-Call Optimization (TCO),
  // sehingga rekursi murni pada poligon >10.000 vertex akan memicu stack overflow.
  // Mengisolasi mutasi hanya di satu combinator ini menjaga seluruh fungsi bisnis tetap immutable.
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
 * Menghitung bounding box WGS84 dan titik pusat satu layer secara lazy.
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
 * Menghitung target fokus kamera peta untuk satu fitur individual.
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
