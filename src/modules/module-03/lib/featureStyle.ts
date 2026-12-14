import type { LayerDisplayMode, LayerPayload } from "../types/map";
import { isValidHexColor } from "./fieldValidation";

interface ResolvedPolygonStyle {
  readonly color: string;
  readonly fillColor: string;
  readonly fillOpacity: number;
  readonly weight: number;
}

interface ResolvedLineStyle {
  readonly color: string;
  readonly weight: number;
  readonly opacity: number;
}

export interface FeatureClassSwatch {
  readonly label: string;
  readonly color: string;
  readonly fillOpacity: number;
}

const CLASS_LABEL_KEYS: ReadonlyArray<string> = [
  "class",
  "classification",
  "condition_class",
  "condition",
  "change_type",
  "land_cover_class",
  "category",
];

const parseUnitFloat = (raw: unknown): number | null => {
  const parsed = typeof raw === "number" ? raw : typeof raw === "string" ? Number(raw) : NaN;
  return Number.isFinite(parsed) && parsed >= 0 && parsed <= 1 ? parsed : null;
};

const parsePositiveFloat = (raw: unknown): number | null => {
  const parsed = typeof raw === "number" ? raw : typeof raw === "string" ? Number(raw) : NaN;
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
};

const readHexProperty = (
  props: Record<string, unknown>,
  keys: ReadonlyArray<string>,
): string | null => {
  const matchedKey = keys.find((key) => {
    const raw = props[key];
    return typeof raw === "string" && isValidHexColor(raw);
  });
  return matchedKey !== undefined ? (props[matchedKey] as string).trim() : null;
};

const readUnitFloat = (
  props: Record<string, unknown>,
  keys: ReadonlyArray<string>,
): number | null => {
  const matchedKey = keys.find((key) => parseUnitFloat(props[key]) !== null);
  return matchedKey !== undefined ? parseUnitFloat(props[matchedKey]) : null;
};

const readPositiveFloat = (
  props: Record<string, unknown>,
  keys: ReadonlyArray<string>,
): number | null => {
  const matchedKey = keys.find((key) => parsePositiveFloat(props[key]) !== null);
  return matchedKey !== undefined ? parsePositiveFloat(props[matchedKey]) : null;
};

const formatClassLabel = (raw: string): string =>
  raw
    .trim()
    .replace(/[_-]+/g, " ")
    .replace(/\b\w/g, (ch) => ch.toUpperCase());

/**
 * Resolves polygon fill/stroke/opacity from GeoJSON Simplestyle properties
 * (`fill`, `stroke`, `fill-opacity`, `stroke-width`), falling back to layer-level display settings.
 * Pure function.
 */
export function resolveFeaturePolygonStyle(
  properties: Record<string, unknown>,
  display: LayerDisplayMode,
): ResolvedPolygonStyle {
  const defaultColor = "color" in display ? display.color : "#3388ff";
  const defaultOpacity = "opacity" in display ? display.opacity : 0.25;

  const fillColor =
    readHexProperty(properties, ["fill", "fill_color", "fillColor"]) ?? defaultColor;
  const color = readHexProperty(properties, ["stroke", "stroke_color", "strokeColor"]) ?? fillColor;
  const fillOpacity =
    readUnitFloat(properties, ["fill-opacity", "fill_opacity", "fillOpacity"]) ?? defaultOpacity;
  const weight = readPositiveFloat(properties, ["stroke-width", "stroke_width"]) ?? 2;

  return { color, fillColor, fillOpacity, weight };
}

/**
 * Resolves polyline color/weight/opacity from GeoJSON Simplestyle properties,
 * falling back to layer-level display settings. Pure function.
 */
export function resolveFeatureLineStyle(
  properties: Record<string, unknown>,
  display: LayerDisplayMode,
): ResolvedLineStyle {
  const defaultColor = "color" in display ? display.color : "#E74C3C";
  const defaultWeight = display.type === "line" ? display.weight || 3 : 3;

  const color = readHexProperty(properties, ["stroke", "color", "fill"]) ?? defaultColor;
  const weight = readPositiveFloat(properties, ["stroke-width", "stroke_width"]) ?? defaultWeight;
  const opacity = readUnitFloat(properties, ["stroke-opacity", "stroke_opacity"]) ?? 1;

  return { color, weight, opacity };
}

/**
 * Resolves point marker fill color from GeoJSON Simplestyle properties
 * (`marker-color`, `fill`, `stroke`), falling back to layer display color. Pure function.
 */
export function resolveFeaturePointColor(
  properties: Record<string, unknown>,
  display: LayerDisplayMode,
): string {
  const defaultColor = "color" in display ? display.color : "#3388ff";
  return readHexProperty(properties, ["marker-color", "fill", "stroke"]) ?? defaultColor;
}

/**
 * Extracts unique per-class color swatches from a spatial result layer (e.g. Module 5 coverage
 * classes low/medium/high, Module 6 condition classes, Module 10 gain/loss). Pure function.
 */
export function extractLayerClassSwatches(layer: LayerPayload): ReadonlyArray<FeatureClassSwatch> {
  const seen = layer.spatial_results.reduce((acc, feature) => {
    const props = feature.properties;
    const fill = readHexProperty(props, ["fill", "fill_color", "marker-color", "stroke"]);
    if (!fill) return acc;

    const rawClass = CLASS_LABEL_KEYS.map((key) => props[key]).find(
      (val): val is string => typeof val === "string" && val.trim().length > 0,
    );
    if (!rawClass) return acc;

    const normalizedKey = `${rawClass.trim().toLowerCase()}|${fill.toLowerCase()}`;
    if (!acc.has(normalizedKey)) {
      const fillOpacity =
        readUnitFloat(props, ["fill-opacity", "fill_opacity", "fillOpacity"]) ?? 0.6;
      acc.set(normalizedKey, {
        label: formatClassLabel(rawClass),
        color: fill,
        fillOpacity,
      });
    }
    return acc;
  }, new Map<string, FeatureClassSwatch>());

  return Array.from(seen.values());
}
