import {
  ANNOTATION_SESSION_LAYER_PREFIX,
  AOI_SESSION_LAYER_PREFIX,
  FLIGHT_SESSION_LAYER_PREFIX,
} from "../config/mapConfig";
import type { LayerState } from "../types/layer";

/**
 * Layer stacking order for the Map Explorer (unified GIS model).
 *
 * The layer list is the single source of truth for both visual draw order and
 * click hit-testing: the first entry is drawn on top and wins clicks first.
 * Every reorderable layer (annotations, spatial results [raster & vector],
 * AOIs, flight photos, and orthomosaics) gets its own Leaflet pane whose
 * z-index follows that order, inside a band above the basemap (tile pane 200)
 * and below measurement tools (450) and popups (700).
 */

/** Lowest pane z-index used for a reorderable map layer. */
export const LAYER_PANE_Z_MIN = 240;
/** Highest pane z-index used for a reorderable map layer (below measurementPane 450). */
export const LAYER_PANE_Z_MAX = 440;

/** Stable synthetic layer id for the unified AOI layer entry in Layer List. */
export const AOI_LAYER_ID = "aoi_polygons";

/** Stable synthetic layer id for the unified Spatial Annotations layer entry in Layer List. */
export const ANNOTATIONS_LAYER_ID = "spatial_annotations";

/**
 * Default rank for a layer the user has not placed yet: annotations on top,
 * then analysis results, AOIs, flight photos / imagery, orthomosaics at the bottom.
 */
const defaultRank = (layer: LayerState): number => {
  switch (layer.category) {
    case "annotation":
      return 0;
    case "spatial_result":
      return 1;
    case "aoi":
      return 2;
    case "raster":
      return 4;
    default:
      return 3;
  }
};

/**
 * Sorts layers into stacking order (top first). Layers missing from `order` are new:
 * they go above the saved ones, ranked by category, keeping their input order on ties.
 */
export function applyLayerOrder(
  layers: ReadonlyArray<LayerState>,
  order: ReadonlyArray<string>,
): LayerState[] {
  const position = new Map(order.map((id, index) => [id, index]));
  const keyed = layers.map((layer, index) => ({
    layer,
    index,
    saved: position.get(layer.layer_id),
  }));
  const fresh = keyed
    .filter((entry) => entry.saved === undefined)
    .sort((a, b) => defaultRank(a.layer) - defaultRank(b.layer) || a.index - b.index);
  const saved = keyed
    .filter((entry) => entry.saved !== undefined)
    .sort((a, b) => (a.saved ?? 0) - (b.saved ?? 0));
  const ordered = [...fresh, ...saved].map((entry) => entry.layer);
  return ordered.map((layer, index) => ({
    ...layer,
    z_index: layerPaneZIndex(index, ordered.length),
  }));
}

/** Pane z-index for the layer at `index` (0 = top) of a list of `count` layers. */
export function layerPaneZIndex(index: number, count: number): number {
  return Math.max(
    LAYER_PANE_Z_MIN,
    Math.min(LAYER_PANE_Z_MAX, LAYER_PANE_Z_MIN + count - 1 - index),
  );
}

/**
 * Moves `layerId` to `targetIndex` within `ids` (an ordered id list, top first).
 * Returns the list unchanged when the id is unknown or already there.
 */
export function moveLayerId(
  ids: ReadonlyArray<string>,
  layerId: string,
  targetIndex: number,
): string[] {
  const from = ids.indexOf(layerId);
  if (from < 0) return [...ids];
  const rest = ids.filter((id) => id !== layerId);
  const to = Math.max(0, Math.min(rest.length, targetIndex));
  if (to === from) return [...ids];
  return [...rest.slice(0, to), layerId, ...rest.slice(to)];
}

/**
 * Moves `layerId` within the full order when the user drags it in a filtered view.
 * `visibleIds` is the filtered list as shown (top first) and `targetIndex` the drop
 * position in it, counted with the dragged layer removed. Hidden layers keep their
 * place relative to each other.
 */
export function moveLayerWithinView(
  allIds: ReadonlyArray<string>,
  visibleIds: ReadonlyArray<string>,
  layerId: string,
  targetIndex: number,
): string[] {
  if (!allIds.includes(layerId)) return [...allIds];
  const visibleRest = visibleIds.filter((id) => id !== layerId);
  const rest = allIds.filter((id) => id !== layerId);
  const anchor = visibleRest[Math.max(0, targetIndex)];
  const insertAt =
    anchor !== undefined
      ? rest.indexOf(anchor)
      : visibleRest.length > 0
        ? rest.indexOf(visibleRest[visibleRest.length - 1]) + 1
        : rest.length;
  return moveLayerId(allIds, layerId, insertAt < 0 ? rest.length : insertAt);
}

/** Leaflet pane name for a reorderable layer (ids may hold characters a CSS class can't). */
export function layerPaneName(layerId: string): string {
  return `aapLayer_${layerId.replace(/[^A-Za-z0-9_-]/g, "_")}`;
}

/** Minimal map surface used by {@link ensureLayerPane}, so it can be tested without Leaflet. */
export interface PaneHost {
  getPane(name: string): HTMLElement | undefined;
  createPane(name: string): HTMLElement;
}

/**
 * Returns the pane name for `layerId`, creating the pane if needed and setting its
 * z-index. Raster panes take clicks (`aap-raster-click-layer`), like the old ortho pane.
 */
export function ensureLayerPane(map: PaneHost, layerId: string, zIndex: number): string {
  const name = layerPaneName(layerId);
  const pane = map.getPane(name) ?? map.createPane(name);
  pane.classList.add("aap-raster-click-layer");
  pane.style.zIndex = String(zIndex);
  return name;
}

export interface SavedLayerPref {
  is_visible: boolean;
  opacity: number;
}

/**
 * Mengembalikan `true` jika baris tabel `layer` merupakan penyimpan preferensi untuk layer
 * dinamis (`session_images`, `aoi`, `annotation`) yang eksistensinya ditentukan oleh tabel sumber.
 */
export function isSyntheticLayerSource(layer: LayerState): boolean {
  const src = layer.source_type?.toLowerCase();
  return (
    src === "session_images" ||
    src === "aoi" ||
    src === "annotation" ||
    layer.layer_id === AOI_LAYER_ID ||
    layer.layer_id === ANNOTATIONS_LAYER_ID ||
    layer.layer_id.startsWith(FLIGHT_SESSION_LAYER_PREFIX) ||
    layer.layer_id.startsWith(AOI_SESSION_LAYER_PREFIX) ||
    layer.layer_id.startsWith(ANNOTATION_SESSION_LAYER_PREFIX)
  );
}

/**
 * Memisahkan baris tabel SQLite `layer` menjadi:
 * - `persistentLayers`: layer Orthomosaic & Spatial Result yang dirender langsung dari DB.
 * - `savedPrefsById`: kamus preferensi (`is_visible`, `opacity`) untuk semua layer dinamis
 *   agar sesi/AOI/anotasi tidak pernah muncul sebagai ghost layer bila entitas aslinya kosong.
 */
export function partitionDbLayerRows(dbLayers: ReadonlyArray<LayerState>): {
  persistentLayers: LayerState[];
  savedPrefsById: Record<string, SavedLayerPref>;
} {
  const persistentLayers = dbLayers.filter((layer) => !isSyntheticLayerSource(layer));
  const savedPrefsById = dbLayers.reduce<Record<string, SavedLayerPref>>((acc, layer) => {
    const pref: SavedLayerPref = { is_visible: layer.is_visible, opacity: layer.opacity };
    acc[layer.layer_id] = pref;
    if (layer.source_id && layer.source_id !== layer.layer_id) {
      acc[layer.source_id] = pref;
    }
    return acc;
  }, {});

  return { persistentLayers, savedPrefsById };
}

/**
 * Mengekstrak urutan `layer_id` tersimpan (top-first) dari baris tabel SQLite `layer`.
 * Hanya baris yang sudah pernah diurutkan (`z_index >= LAYER_PANE_Z_MIN`) yang masuk urutan;
 * layer baru (`z_index < LAYER_PANE_Z_MIN`) otomatis ditempatkan di atas sesuai `defaultRank`.
 */
export function extractSavedOrderFromDbLayers(dbLayers: ReadonlyArray<LayerState>): string[] {
  return [...dbLayers]
    .filter((layer) => layer.z_index >= LAYER_PANE_Z_MIN)
    .sort((a, b) => b.z_index - a.z_index || a.layer_id.localeCompare(b.layer_id))
    .map((layer) => layer.layer_id);
}
