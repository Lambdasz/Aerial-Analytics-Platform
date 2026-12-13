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

// Inisialisasi proaktif root path jika berjalan di lingkungan Tauri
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
 * Menyimpan path root storage dari backend untuk resolusi convertFileSrc di desktop.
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
 * Mendaftarkan listener saat path storage root selesai diinisialisasi dari backend Tauri.
 */
export function subscribeStorageRoot(listener: () => void): () => void {
  storageRootListeners.add(listener);
  return () => {
    storageRootListeners.delete(listener);
  };
}

export function isSafeImageUrl(url: string): boolean {
  for (const character of url) {
    const code = character.charCodeAt(0);
    if (code <= 0x1f || code === 0x7f) return false;
  }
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
 * Kamus standar mapping key teknis bawaan plugin ke label, unit, dan kind.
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
};

/**
 * Mengubah string snake_case menjadi label Title Case (misal: "mean_score" -> "Mean Score").
 */
export function humanizeKey(key: string): string {
  return key
    .replace(/_/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase())
    .trim();
}

/**
 * Menurunkan kind dari tipe nilai runtime.
 */
export function inferFieldKind(value: unknown): FieldKind {
  if (typeof value === "number") return "number";
  if (typeof value === "boolean") return "boolean";
  return "text";
}

/**
 * Menyelesaikan daftar definisi field yang aktif.
 *
 * Jika `fieldsDef` sudah tersimpan:
 * 1. Gunakan field yang ada.
 * 2. Tambahkan key baru bawaan plugin yang belum tercatat di akhir daftar.
 *
 * Jika `fieldsDef` belum ada:
 * 1. Telusuri seluruh properties dari semua fitur secara urut kemunculan pertama.
 * 2. Cocokkan dengan kamus standar atau buat fallback otomatis.
 */
export function resolveDisplayFields(
  savedFields: FieldDef[] | null | undefined,
  featuresProperties: Record<string, unknown>[] = [],
): FieldDef[] {
  // Kumpulkan seluruh key dari data aktual (abaikan reserved keys)
  const encounteredKeys: string[] = [];
  const keyTypeMap = new Map<string, FieldKind>();

  for (const props of featuresProperties) {
    if (!props || typeof props !== "object") continue;
    for (const [k, v] of Object.entries(props)) {
      if (isReservedKey(k)) continue;
      if (!encounteredKeys.includes(k)) {
        encounteredKeys.push(k);
        keyTypeMap.set(k, inferFieldKind(v));
      }
    }
  }

  if (savedFields && savedFields.length > 0) {
    const result: FieldDef[] = [...savedFields];
    const existingKeySet = new Set(result.map((f) => f.key.toLowerCase()));

    // Tambahkan key baru yang belum terdaftar di posisi akhir
    for (const key of encounteredKeys) {
      if (!existingKeySet.has(key.toLowerCase())) {
        const dict = STANDARD_FIELD_DICTIONARY[key.toLowerCase()];
        result.push({
          key,
          label: dict ? translate(dict.labelKey) : humanizeKey(key),
          unit: dict ? dict.unit : null,
          visible: true,
          custom: false,
          kind: dict ? dict.kind : keyTypeMap.get(key) || "text",
        });
        existingKeySet.add(key.toLowerCase());
      }
    }
    return result;
  }

  // Jika belum ada fields tersimpan, bentuk dari seluruh kemunculan key
  return encounteredKeys.map((key) => {
    const dict = STANDARD_FIELD_DICTIONARY[key.toLowerCase()];
    return {
      key,
      label: dict ? translate(dict.labelKey) : humanizeKey(key),
      unit: dict ? dict.unit : null,
      visible: true,
      custom: false,
      kind: dict ? dict.kind : keyTypeMap.get(key) || "text",
    };
  });
}

/**
 * Format nilai properti untuk tampilan popup atau tabel dengan unit dan locale ID.
 */
export function formatFieldValue(val: unknown, unit?: string | null, kind?: FieldKind): string {
  if (val === null || val === undefined) return "-";

  let formatted = "";
  if (typeof val === "boolean" || kind === "boolean") {
    formatted = val ? translate("common.yes") : translate("common.no");
  } else if (typeof val === "number" || kind === "number") {
    const num = Number(val);
    if (Number.isFinite(num)) {
      formatted = formatNumber(getLocale(), num, { maximumFractionDigits: 4 });
    } else if (typeof val === "number") {
      formatted = val.toString();
    } else {
      formatted = "";
    }
  } else if (typeof val === "string") {
    formatted = val.trim();
  } else {
    formatted = "";
  }

  if (unit && unit.trim()) {
    return `${formatted} ${unit.trim()}`;
  }
  return formatted;
}

/**
 * Menghasilkan nama representasi fitur untuk pemilih dropdown berdasarkan prioritas field.
 */
export function getFeatureDisplayName(
  feat: { properties?: Record<string, unknown> },
  index: number,
  drafts?: Record<string, unknown>,
): string {
  const props = { ...(feat.properties || {}), ...(drafts || {}) };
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
 * Menstandarisasi URL/path citra untuk tampilan browser maupun Tauri desktop.
 * Mencegah path traversal ("..") dan menangani assetProtocol secara aman.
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

  // 2. Tolak keras path traversal ("..")
  if (trimmed.includes("..")) {
    console.warn("Peringatan Keamanan: Path traversal terdeteksi pada image URL:", trimmed);
    return null;
  }

  // 3. Tangani berkas penyimpanan /map_storage/...
  const storageIdx = trimmed.indexOf("map_storage/");
  if (storageIdx !== -1) {
    const relAfterStorage = trimmed.substring(storageIdx + "map_storage/".length);
    if (isTauri()) {
      const activeRoot = storageRoot || cachedStorageRoot;
      if (!activeRoot) {
        // Jangan gunakan path mentah /map_storage/... sebelum storage root backend siap
        return null;
      }
      const cleanRoot = activeRoot.replace(/\\/g, "/").replace(/\/$/, "");
      const convertedUrl = convertFileSrc(`${cleanRoot}/${relAfterStorage}`);
      return isSafeImageUrl(convertedUrl) ? convertedUrl : null;
    }
    const browserPath = `/${trimmed.substring(storageIdx)}`;
    return isSafeLocalImagePath(browserPath) ? browserPath : null;
  }

  // 4. Aset publik lokal (/sample_drone.*)
  if (trimmed.startsWith("/")) {
    return isSafeLocalImagePath(trimmed) ? trimmed : null;
  }
  const normalizedLocalPath = `/${trimmed}`;
  return isSafeLocalImagePath(normalizedLocalPath) ? normalizedLocalPath : null;
}

/**
 * Resolusi thumbnail untuk kartu sidebar:
 * Prioritas 1: Foto layer (display_preference.image_url)
 * Prioritas 2: Foto fitur pertama (spatial_results[0].image_url atau properties.image_url)
 * Prioritas 3: null (Placeholder No Image)
 */
export function resolveCardThumbnail(
  layerImageUrl: string | null | undefined,
  firstFeatureImageUrl: string | null | undefined,
  storageRoot?: string | null,
): string | null {
  if (layerImageUrl && layerImageUrl.trim()) {
    return resolveImageSrc(layerImageUrl, storageRoot);
  }
  if (firstFeatureImageUrl && firstFeatureImageUrl.trim()) {
    return resolveImageSrc(firstFeatureImageUrl, storageRoot);
  }
  return null;
}

/**
 * Resolusi foto untuk popup fitur peta:
 * Prioritas 1: Foto spesifik fitur tersebut (feature.image_url atau properties.image_url)
 * Prioritas 2: Foto layer (display_preference.image_url)
 * Prioritas 3: null (Placeholder No Image)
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
