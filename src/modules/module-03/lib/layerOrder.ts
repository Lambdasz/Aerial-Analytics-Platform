import type { LayerState } from "../types/layer";

/**
 * Layer stacking order for the Map Explorer.
 *
 * The layer list is the stacking order: the first entry is drawn on top. Raster
 * layers (orthomosaics, flight photos, plugin result images) each get their own
 * Leaflet pane whose z-index follows that order, inside a band that stays above
 * the basemap (tile pane 200) and below AOIs (350) and vector results (400).
 */

/** Lowest pane z-index used for a reorderable raster layer. */
export const LAYER_PANE_Z_MIN = 240;
/** Highest pane z-index used for a reorderable raster layer (below the AOI pane, 350). */
export const LAYER_PANE_Z_MAX = 340;

/** localStorage key holding the saved order (layer ids, top first). */
export const LAYER_ORDER_STORAGE_KEY = "aap_layer_order";

/**
 * Default rank for a layer the user has not placed yet: analysis results on top,
 * then flight photos and other imagery, orthomosaics at the bottom.
 */
const defaultRank = (layer: LayerState): number => {
  switch (layer.category) {
    case "spatial_result":
      return 0;
    case "raster":
      return 2;
    default:
      return 1;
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

/** Reads the saved order, or an empty list when none is stored or it is unreadable. */
export function readSavedLayerOrder(): string[] {
  try {
    const raw = localStorage.getItem(LAYER_ORDER_STORAGE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/** Persists the order; storage failures are ignored (the order then lasts for this session). */
export function saveLayerOrder(ids: ReadonlyArray<string>): void {
  try {
    localStorage.setItem(LAYER_ORDER_STORAGE_KEY, JSON.stringify(ids));
  } catch {
    // ignore
  }
}
