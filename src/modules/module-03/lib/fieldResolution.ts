import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { getStorageRootPath } from "../services/api";
import type { FieldDef, FieldKind } from "../types/spatialResult";
import { isReservedKey } from "./fieldValidation";
import { getLocale, translate, type MessageKey } from "../../../lib/i18n";
import { formatNumber } from "../../../lib/i18n/format";

let cachedStorageRoot: string | null = null;
const storageRootListeners = new Set<() => void>();
const SAFE_DATA_IMAGE_URL =
  /^data:image\/(?:avif|bmp|gif|jpe?g|png|webp);base64,[a-z0-9+/]+={0,2}$/i;
const SAFE_BLOB_IMAGE_URL = /^blob:https?:\/\/[^\s]+$/i;

function isSafeBlobImageUrl(url: string): boolean {
  return SAFE_BLOB_IMAGE_URL.test(url);
}

function notifyStorageRootListeners(): void {
  storageRootListeners.forEach((listener) => {
    listener();
  });
}

// Proactively initialize storage root path when running inside Tauri
if (isTauri()) {
  void getStorageRootPath()
    .then((path) => {
      if (cachedStorageRoot !== path) {
        cachedStorageRoot = path;
        notifyStorageRootListeners();
      }
    })
    .catch(() => {});
}

/**
 * Stores the backend storage root path for desktop `convertFileSrc` resolution.
 */
export function setCachedStorageRoot(root: string | null): void {
  if (cachedStorageRoot !== root) {
    cachedStorageRoot = root;
    notifyStorageRootListeners();
  }
}

export function getCachedStorageRoot(): string | null {
  return cachedStorageRoot;
}

/**
 * Registers a listener notified when the storage root path finishes initializing from the Tauri backend.
 */
export function subscribeStorageRoot(listener: () => void): () => void {
  storageRootListeners.add(listener);
  return () => {
    storageRootListeners.delete(listener);
  };
}

function isSafeImageUrl(url: string): boolean {
  const hasControlChar = Array.from(url).some((character) => {
    const code = character.charCodeAt(0);
    return code <= 0x1f || code === 0x7f;
  });
  if (hasControlChar) return false;
  if (SAFE_DATA_IMAGE_URL.test(url)) return true;
  if (url.startsWith("/") && !url.startsWith("//")) return true;

  try {
    const parsed = new URL(url);
    if (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      parsed.hostname &&
      !parsed.username &&
      !parsed.password
    ) {
      return true;
    }

    if (parsed.protocol === "asset:" && parsed.hostname === "localhost") {
      return true;
    }

    return (
      parsed.protocol === "blob:" &&
      typeof window !== "undefined" &&
      parsed.origin === window.location.origin
    );
  } catch {
    return false;
  }
}

/**
 * Standard dictionary mapping built-in plugin technical keys to labels, units, and kinds.
 */
export const STANDARD_FIELD_DICTIONARY: Record<
  string,
  { labelKey: MessageKey; unit: string | null; kind: FieldKind }
> = {
  tree_id: { labelKey: "m03.field.tree_id", unit: null, kind: "text" },
  confidence: { labelKey: "m03.field.confidence", unit: null, kind: "number" },
  height_est_m: { labelKey: "m03.field.height_est_m", unit: "m", kind: "number" },
  crown_diameter_m: { labelKey: "m03.field.crown_diameter_m", unit: "m", kind: "number" },
  health_status: { labelKey: "m03.field.health_status", unit: null, kind: "text" },
  detector_run_id: { labelKey: "m03.field.detector_run_id", unit: null, kind: "text" },
  land_cover_class: { labelKey: "m03.field.land_cover_class", unit: null, kind: "text" },
  area_sqm: { labelKey: "m03.field.area_sqm", unit: "m²", kind: "number" },
  path_id: { labelKey: "m03.field.path_id", unit: null, kind: "text" },
  path_type: { labelKey: "m03.field.path_type", unit: null, kind: "text" },
  type: { labelKey: "m03.field.type", unit: null, kind: "text" },
  length_m: { labelKey: "m03.field.length_m", unit: "m", kind: "number" },
  surface_condition: { labelKey: "m03.field.surface_condition", unit: null, kind: "text" },
  vegetation_index_type: { labelKey: "m03.field.vegetation_index_type", unit: null, kind: "text" },
  mean_greenness_score: { labelKey: "m03.field.mean_greenness_score", unit: null, kind: "number" },
  plot_id: { labelKey: "m03.field.plot_id", unit: null, kind: "text" },
  damage_level: { labelKey: "m03.field.damage_level", unit: null, kind: "text" },
  damage_percent: { labelKey: "m03.field.damage_percent", unit: "%", kind: "number" },
  affected_area_sqm: { labelKey: "m03.field.affected_area_sqm", unit: "m²", kind: "number" },
  inspected: { labelKey: "m03.field.inspected", unit: null, kind: "boolean" },
  catatan: { labelKey: "m03.field.catatan", unit: null, kind: "text" },
  green_coverage: { labelKey: "m03.field.green_coverage", unit: "%", kind: "number" },
  mean_green: { labelKey: "m03.field.mean_green", unit: null, kind: "number" },
  coverage_percentage: { labelKey: "m03.field.coverage_percentage", unit: "%", kind: "number" },
  vegetation_area_sqm: { labelKey: "m03.field.vegetation_area_sqm", unit: "m²", kind: "number" },
  total_area_sqm: { labelKey: "m03.field.total_area_sqm", unit: "m²", kind: "number" },
  vegetation_coverage_pct: {
    labelKey: "m03.field.vegetation_coverage_pct",
    unit: "%",
    kind: "number",
  },
  mean_vari: { labelKey: "m03.field.mean_vari", unit: null, kind: "number" },
  vigorous_pct: { labelKey: "m03.field.vigorous_pct", unit: "%", kind: "number" },
  moderate_stress_pct: { labelKey: "m03.field.moderate_stress_pct", unit: "%", kind: "number" },
  severe_stress_pct: { labelKey: "m03.field.severe_stress_pct", unit: "%", kind: "number" },
  dominant_condition: { labelKey: "m03.field.dominant_condition", unit: null, kind: "text" },
  yellowing_pct: { labelKey: "m03.field.yellowing_pct", unit: "%", kind: "number" },
  browning_pct: { labelKey: "m03.field.browning_pct", unit: "%", kind: "number" },
  tree_count: { labelKey: "m03.field.tree_count", unit: null, kind: "number" },
  avg_confidence: { labelKey: "m03.field.avg_confidence", unit: null, kind: "number" },
  analysis_area_m2: { labelKey: "m03.field.analysis_area_m2", unit: "m²", kind: "number" },
  tree_density: { labelKey: "m03.field.tree_density", unit: null, kind: "number" },
  vegetation_pct: { labelKey: "m03.field.vegetation_pct", unit: "%", kind: "number" },
  bare_soil_pct: { labelKey: "m03.field.bare_soil_pct", unit: "%", kind: "number" },
  water_pct: { labelKey: "m03.field.water_pct", unit: "%", kind: "number" },
  built_up_pct: { labelKey: "m03.field.built_up_pct", unit: "%", kind: "number" },
  gsd_m: { labelKey: "m03.field.gsd_m", unit: "m/px", kind: "number" },
  gsd_m_per_px: { labelKey: "m03.field.gsd_m_per_px", unit: "m/px", kind: "number" },
  method_used: { labelKey: "m03.field.method_used", unit: null, kind: "text" },
};

/**
 * Converts a snake_case string into a Title Case label (e.g., "mean_score" -> "Mean Score").
 */
export function humanizeKey(key: string): string {
  return key
    .replace(/_/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase())
    .trim();
}

/**
 * Infers the field kind from a runtime value type.
 */
export function inferFieldKind(value: unknown): FieldKind {
  if (typeof value === "number") return "number";
  if (typeof value === "boolean") return "boolean";
  return "text";
}

/**
 * Infers the display unit from a plugin metric/attribute key name
 * when the key is not listed in `STANDARD_FIELD_DICTIONARY`.
 */
export function inferMetricUnit(key: string): string | null {
  const lower = key.toLowerCase();
  if (lower.endsWith("_pct") || lower.endsWith("_percentage") || lower.endsWith("_percent")) {
    return "%";
  }
  if (lower.endsWith("_sqm") || lower.endsWith("_m2") || lower.endsWith("_sq_m")) {
    return "m²";
  }
  if (lower.endsWith("_m_per_px") || lower === "gsd_m") {
    return "m/px";
  }
  if (lower.endsWith("_deg") || lower.endsWith("_degrees")) {
    return "°";
  }
  if (lower.endsWith("_pixels") || lower === "total_pixels") {
    return "px";
  }
  if (lower.endsWith("_m") && !lower.endsWith("_sqm") && !lower.endsWith("_sq_m")) {
    return "m";
  }
  return null;
}

function buildDefaultFieldDef(key: string, inferredKind: FieldKind): FieldDef {
  const dict = STANDARD_FIELD_DICTIONARY[key.toLowerCase()];
  return {
    key,
    label: dict ? translate(dict.labelKey) : humanizeKey(key),
    unit: dict ? dict.unit : inferMetricUnit(key),
    visible: true,
    custom: false,
    kind: dict ? dict.kind : inferredKind,
  };
}

/**
 * Resolves the active field definition list functionally (without `for` loops).
 *
 * If `fieldsDef` is already saved:
 * 1. Keep the existing fields.
 * 2. Append any newly discovered built-in plugin keys at the end of the list.
 *
 * If `fieldsDef` does not exist yet:
 * 1. Scan all properties across all features in order of first appearance.
 * 2. Match against the standard dictionary or fall back automatically + `inferMetricUnit`.
 */
export function resolveDisplayFields(
  savedFields: FieldDef[] | null | undefined,
  featuresProperties: Record<string, unknown>[] = [],
): FieldDef[] {
  const discovered = featuresProperties
    .filter((props): props is Record<string, unknown> =>
      Boolean(props && typeof props === "object"),
    )
    .flatMap((props) => Object.entries(props))
    .filter(([key]) => !isReservedKey(key))
    .reduce<{ keys: string[]; kinds: Map<string, FieldKind> }>(
      (acc, [key, value]) => {
        if (!acc.kinds.has(key)) {
          acc.keys.push(key);
          acc.kinds.set(key, inferFieldKind(value));
        }
        return acc;
      },
      { keys: [], kinds: new Map<string, FieldKind>() },
    );

  if (savedFields && savedFields.length > 0) {
    const existingKeys = new Set(savedFields.map((f) => f.key.toLowerCase()));
    const appended = discovered.keys
      .filter((key) => {
        const lower = key.toLowerCase();
        if (existingKeys.has(lower)) return false;
        existingKeys.add(lower);
        return true;
      })
      .map((key) => buildDefaultFieldDef(key, discovered.kinds.get(key) ?? "text"));

    return [...savedFields, ...appended];
  }

  return discovered.keys.map((key) =>
    buildDefaultFieldDef(key, discovered.kinds.get(key) ?? "text"),
  );
}

function formatRawFieldValue(val: unknown, kind?: FieldKind): string {
  if (typeof val === "boolean" || kind === "boolean") {
    return val ? translate("common.yes") : translate("common.no");
  }
  if (typeof val === "number" || kind === "number") {
    const num = Number(val);
    if (Number.isFinite(num)) {
      return formatNumber(getLocale(), num, { maximumFractionDigits: 4 });
    }
    return typeof val === "number" ? val.toString() : "";
  }
  if (typeof val === "string") {
    return val.trim();
  }
  return "";
}

/**
 * Formats a property value for detail or table display using its unit and active locale.
 */
export function formatFieldValue(val: unknown, unit?: string | null, kind?: FieldKind): string {
  if (val === null || val === undefined) return "-";

  const formatted = formatRawFieldValue(val, kind);
  if (unit && unit.trim()) {
    return `${formatted} ${unit.trim()}`;
  }
  return formatted;
}

/**
 * Generates a feature display name for the mini-popup and inspector based on field priority.
 */
export function getFeatureDisplayName(
  feat: { properties?: Record<string, unknown> },
  index: number,
  drafts?: Record<string, unknown>,
): string {
  const props = { ...(feat.properties || {}), ...(drafts || {}) };
  if (props.cell && typeof props.cell === "string") {
    return translate("m03.feature.cell", { id: props.cell });
  }
  if (props.tree_id && typeof props.tree_id === "string") {
    return translate("m03.feature.tree", { id: props.tree_id });
  }
  if (props.path_id && typeof props.path_id === "string") {
    return translate("m03.feature.path", { id: props.path_id });
  }
  if (props.plot_id && typeof props.plot_id === "string") {
    return translate("m03.feature.plot", { id: props.plot_id });
  }
  if (props.land_cover_class && typeof props.land_cover_class === "string") {
    return translate("m03.feature.cover", { id: props.land_cover_class });
  }
  if (props.vegetation_index_type && typeof props.vegetation_index_type === "string") {
    return translate("m03.feature.vegetation", { id: props.vegetation_index_type });
  }
  return translate("m03.feature.numbered", { n: index + 1 });
}

/**
 * Normalizes an image URL/path for both browser and Tauri desktop display.
 * Prevents path traversal ("..") and handles assetProtocol safely.
 */
export function resolveImageSrc(
  rawUrl: string | null | undefined,
  storageRoot?: string | null,
): string | null {
  if (!rawUrl) return null;
  const trimmed = rawUrl.trim().replace(/\\/g, "/");
  if (!trimmed) return null;

  const isSafeLocalImagePath = (value: string): boolean => {
    if (!value.startsWith("/")) return false;
    if (value.includes("..")) return false;
    if (/[<>"'`\\\s]/.test(value)) return false;
    return /^\/[a-z0-9._~!$&()*+,;=:@/%-]+$/i.test(value);
  };

  // 1. Allow only safe image schemes; reject active SVG and other data URLs.
  if (/^blob:/i.test(trimmed)) {
    return isSafeBlobImageUrl(trimmed) ? trimmed : null;
  }
  if (/^(https?:\/\/|data:|asset:)/i.test(trimmed)) {
    return isSafeImageUrl(trimmed) ? trimmed : null;
  }

  // Protocol-relative URLs can escape the app origin.
  if (trimmed.startsWith("//")) {
    return null;
  }

  // Reject unsafe URI schemes (javascript:, vbscript:, file:, etc.) while allowing Windows drive letters (C:/...)
  if (/^[a-z][a-z0-9+.-]*:/i.test(trimmed) && !/^[a-z]:\//i.test(trimmed)) {
    return null;
  }

  // 2. Strictly reject path traversal ("..")
  if (trimmed.includes("..")) {
    console.warn("Peringatan Keamanan: Path traversal terdeteksi pada image URL:", trimmed);
    return null;
  }

  // 3. Handle /map_storage/... storage files
  const storageIdx = trimmed.indexOf("map_storage/");
  if (storageIdx !== -1) {
    const relAfterStorage = trimmed.substring(storageIdx + "map_storage/".length);
    if (isTauri()) {
      const activeRoot = storageRoot || cachedStorageRoot;
      if (!activeRoot) {
        // Do not use a raw /map_storage/... path before the backend storage root is ready
        return null;
      }
      const cleanRoot = activeRoot.replace(/\\/g, "/").replace(/\/$/, "");
      const convertedUrl = convertFileSrc(`${cleanRoot}/${relAfterStorage}`);
      return isSafeImageUrl(convertedUrl) ? convertedUrl : null;
    }
    const browserPath = `/${trimmed.substring(storageIdx)}`;
    return isSafeLocalImagePath(browserPath) ? browserPath : null;
  }

  // 4. Local public assets (/sample_drone.*)
  if (trimmed.startsWith("/")) {
    return isSafeLocalImagePath(trimmed) ? trimmed : null;
  }
  const normalizedLocalPath = `/${trimmed}`;
  return isSafeLocalImagePath(normalizedLocalPath) ? normalizedLocalPath : null;
}

/**
 * Resolves the photo URL for feature/layer details:
 * Priority 1: Feature-specific photo (feature.image_url or properties.image_url)
 * Priority 2: Layer photo (display_preference.image_url)
 * Priority 3: null (no photo)
 */
export function resolveFeaturePhoto(
  featureImageUrl: string | null | undefined,
  layerImageUrl: string | null | undefined,
  storageRoot?: string | null,
): string | null {
  if (featureImageUrl && featureImageUrl.trim()) {
    return resolveImageSrc(featureImageUrl, storageRoot);
  }
  if (layerImageUrl && layerImageUrl.trim()) {
    return resolveImageSrc(layerImageUrl, storageRoot);
  }
  return null;
}
