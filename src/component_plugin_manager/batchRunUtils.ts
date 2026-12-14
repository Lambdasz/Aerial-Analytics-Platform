import type { StoredImage } from "../modules/module-01/sessionCommands";
import type { BatchPreflightReport, BatchTargetScope, PluginSummary } from "../types/plugin";

export const BATCH_ORDER_STORAGE_KEY = "aap_plugin_batch_order";

export type BatchScopeMode = "project" | "session" | "image";

export interface ImageCounts {
  total: number;
  analysable: number;
  skippedDngs: number;
}

export interface LocalOrderViolation {
  consumerId: string;
  consumerName: string;
  producerId: string;
  producerName: string;
  artifact: string;
}

export interface PreflightAsyncResult {
  key: string;
  report: BatchPreflightReport | null;
  error: string | null;
}

export interface PreflightUiState {
  isChecking: boolean;
  report: BatchPreflightReport | null;
  error: string | null;
}

/**
 * Derives UI-facing preflight inspection state keyed by `inspectKey`, so switching
 * scope or reordering immediately clears any previous inspection error/report.
 */
export function derivePreflightUiState(
  inspectKey: string | null,
  result: PreflightAsyncResult | null,
): PreflightUiState {
  if (inspectKey === null) {
    return { isChecking: false, report: null, error: null };
  }
  if (!result || result.key !== inspectKey) {
    return { isChecking: true, report: null, error: null };
  }
  return {
    isChecking: false,
    report: result.report,
    error: result.error,
  };
}

/** Deterministic comparator matching backend `(name_lowercase, id)` tie-breaking. */
function comparePluginsByName(a: PluginSummary, b: PluginSummary): number {
  const byName = a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  return byName !== 0 ? byName : a.id.localeCompare(b.id);
}

/** Topological Kahn sort using `rankOf` primary key and alphabetical tie-break. */
function topologicalOrder(
  plugins: readonly PluginSummary[],
  rankOf: readonly number[],
): PluginSummary[] {
  if (plugins.length <= 1) return [...plugins];

  const indexById = new Map<string, number>();
  plugins.forEach((p, idx) => {
    if (!indexById.has(p.id)) indexById.set(p.id, idx);
  });

  const n = plugins.length;
  const inDegree = new Array<number>(n).fill(0);
  const dependents: number[][] = Array.from({ length: n }, () => []);
  const seenEdges = new Set<string>();

  for (let consumerIdx = 0; consumerIdx < n; consumerIdx += 1) {
    for (const rule of plugins[consumerIdx].consumes ?? []) {
      const producerIdx = indexById.get(rule.from_plugin);
      if (producerIdx === undefined || producerIdx === consumerIdx) continue;
      const edgeKey = `${producerIdx}->${consumerIdx}`;
      if (!seenEdges.has(edgeKey)) {
        seenEdges.add(edgeKey);
        dependents[producerIdx].push(consumerIdx);
        inDegree[consumerIdx] += 1;
      }
    }
  }

  const compareReady = (aIdx: number, bIdx: number): number => {
    const byRank = rankOf[aIdx] - rankOf[bIdx];
    return byRank !== 0 ? byRank : comparePluginsByName(plugins[aIdx], plugins[bIdx]);
  };

  const ready: number[] = [];
  for (let idx = 0; idx < n; idx += 1) {
    if (inDegree[idx] === 0) ready.push(idx);
  }
  ready.sort(compareReady);

  const visited = new Array<boolean>(n).fill(false);
  const ordered: PluginSummary[] = [];

  while (ready.length > 0) {
    const idx = ready.shift()!;
    if (visited[idx]) continue;
    visited[idx] = true;
    ordered.push(plugins[idx]);

    let added = false;
    for (const depIdx of dependents[idx]) {
      inDegree[depIdx] -= 1;
      if (inDegree[depIdx] === 0) {
        ready.push(depIdx);
        added = true;
      }
    }
    if (added) ready.sort(compareReady);
  }

  const remaining: number[] = [];
  for (let idx = 0; idx < n; idx += 1) {
    if (!visited[idx]) remaining.push(idx);
  }
  remaining.sort(compareReady);
  for (const idx of remaining) {
    ordered.push(plugins[idx]);
  }
  return ordered;
}

/** Collects all downstream plugin IDs (direct or transitive) that consume `producerId`. */
function collectTransitiveDependents(
  producerId: string,
  allPluginsById: ReadonlyMap<string, PluginSummary>,
): Set<string> {
  const reverse = new Map<string, string[]>();
  for (const plugin of allPluginsById.values()) {
    for (const rule of plugin.consumes ?? []) {
      const list = reverse.get(rule.from_plugin) ?? [];
      list.push(plugin.id);
      reverse.set(rule.from_plugin, list);
    }
  }
  const seen = new Set<string>();
  const queue = [...(reverse.get(producerId) ?? [])];
  while (queue.length > 0) {
    const id = queue.shift()!;
    if (seen.has(id)) continue;
    seen.add(id);
    for (const next of reverse.get(id) ?? []) {
      if (!seen.has(next)) queue.push(next);
    }
  }
  return seen;
}

/** Returns true if a stored image row represents a raw DNG file. */
export function isDngImage(image: StoredImage): boolean {
  if (image.format !== null) {
    return image.format.toLowerCase() === "dng";
  }
  return image.filePath.toLowerCase().endsWith(".dng");
}

/** Returns true if an image is a standalone DNG with no paired JPEG sibling. */
export function isStandaloneDng(image: StoredImage): boolean {
  return isDngImage(image) && (image.rawSiblingId === null || image.analysisReady === false);
}

/** Returns true if an image is an RGB frame ready for plugin execution. */
export function isAnalysableRgbImage(image: StoredImage): boolean {
  return !isDngImage(image) && image.analysisReady !== false;
}

/** Aggregates total, analysable RGB, and standalone DNG counts in one pure pass. */
export function summarizeImages(images: readonly StoredImage[]): ImageCounts {
  return images.reduce<ImageCounts>(
    (acc, image) => ({
      total: acc.total + 1,
      analysable: acc.analysable + (isAnalysableRgbImage(image) ? 1 : 0),
      skippedDngs: acc.skippedDngs + (isStandaloneDng(image) ? 1 : 0),
    }),
    { total: 0, analysable: 0, skippedDngs: 0 },
  );
}

/** Extracts the file name segment from a filesystem path. */
export function fileNameOf(filePath: string): string {
  return filePath.split(/[/\\]/).pop() ?? filePath;
}

/** Filters session images strictly by file name (ignoring parent library path segments). */
export function filterImagesByName(
  images: readonly StoredImage[],
  query: string,
): readonly StoredImage[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return images;
  return images.filter((image) => fileNameOf(image.filePath).toLowerCase().includes(normalized));
}

/** Sorts plugins topologically so declared upstream producers run ahead of consumers. */
export function sortPluginsTopologically(plugins: readonly PluginSummary[]): PluginSummary[] {
  return topologicalOrder(
    plugins,
    plugins.map(() => 0),
  );
}

/**
 * Reconciles a persisted plugin ID order against currently enabled plugins:
 * drops disabled/removed entries, keeps saved relative ordering, and inserts
 * any newly discovered upstream producer immediately ahead of its earliest consumer.
 */
export function reconcilePluginOrder(
  enabledPlugins: readonly PluginSummary[],
  savedOrder: readonly string[],
): string[] {
  if (enabledPlugins.length === 0) return [];
  const byId = new Map(enabledPlugins.map((plugin) => [plugin.id, plugin]));
  if (savedOrder.length === 0) {
    return sortPluginsTopologically(enabledPlugins).map((plugin) => plugin.id);
  }

  const kept: string[] = [];
  const seen = new Set<string>();
  for (const id of savedOrder) {
    if (byId.has(id) && !seen.has(id)) {
      seen.add(id);
      kept.push(id);
    }
  }

  const newlyDiscovered = sortPluginsTopologically(
    enabledPlugins.filter((plugin) => !seen.has(plugin.id)),
  );
  const result = [...kept];
  for (const added of newlyDiscovered) {
    const dependents = collectTransitiveDependents(added.id, byId);
    const earliestIdx = result.findIndex((id) => dependents.has(id));
    if (earliestIdx >= 0) {
      result.splice(earliestIdx, 0, added.id);
    } else {
      result.push(added.id);
    }
  }
  return result;
}

/** Moves `draggedId` to `targetIndex` within the list excluding `draggedId`. Pure. */
export function reorderIds(
  ids: readonly string[],
  draggedId: string,
  targetIndex: number,
): string[] {
  if (!ids.includes(draggedId)) return [...ids];
  const rest = ids.filter((id) => id !== draggedId);
  const clamped = Math.max(0, Math.min(rest.length, targetIndex));
  return [...rest.slice(0, clamped), draggedId, ...rest.slice(clamped)];
}

/** Moves `id` up (`delta = -1`) or down (`delta = 1`) by one slot. Pure. */
export function moveIdByStep(ids: readonly string[], id: string, delta: -1 | 1): string[] {
  const index = ids.indexOf(id);
  if (index < 0) return [...ids];
  const next = Math.max(0, Math.min(ids.length - 1, index + delta));
  if (next === index) return [...ids];
  return reorderIds(ids, id, next);
}

/** Materializes `enabledPlugins` in `orderedIds` sequence, appending any stragglers topologically. */
export function resolveOrderedPlugins(
  enabledPlugins: readonly PluginSummary[],
  orderedIds: readonly string[],
): PluginSummary[] {
  const byId = new Map(enabledPlugins.map((plugin) => [plugin.id, plugin]));
  const seen = new Set<string>();
  const ordered: PluginSummary[] = [];

  for (const id of orderedIds) {
    const plugin = byId.get(id);
    if (plugin && !seen.has(id)) {
      seen.add(id);
      ordered.push(plugin);
    }
  }

  const remaining = sortPluginsTopologically(
    enabledPlugins.filter((plugin) => !seen.has(plugin.id)),
  );
  return [...ordered, ...remaining];
}

/** Immutably toggles `pluginId` inside the selected plugin ID list. */
export function togglePluginSelection(selectedIds: readonly string[], pluginId: string): string[] {
  return selectedIds.includes(pluginId)
    ? selectedIds.filter((id) => id !== pluginId)
    : [...selectedIds, pluginId];
}

/** Resolves the ordered subset of currently enabled plugins chosen for this run. */
export function resolveSelectedPlugins(
  orderedPlugins: readonly PluginSummary[],
  selectedIds: readonly string[],
): PluginSummary[] {
  const chosen = new Set(selectedIds);
  return orderedPlugins.filter((plugin) => chosen.has(plugin.id));
}

/**
 * Produces the explicit ordered IPC `pluginIds` array so backend batch planning
 * always follows the user's chosen sequence instead of falling back to defaults.
 */
export function batchPluginIdsPayload(selectedPlugins: readonly PluginSummary[]): string[] {
  return selectedPlugins.map((plugin) => plugin.id);
}

/** Detects in-queue order violations where both consumer and producer are selected out of order. */
export function findLocalOrderViolations(
  selectedPlugins: readonly PluginSummary[],
): LocalOrderViolation[] {
  const positionById = new Map<string, number>();
  const nameById = new Map<string, string>();
  selectedPlugins.forEach((plugin, idx) => {
    positionById.set(plugin.id, idx);
    nameById.set(plugin.id, plugin.name);
  });

  const violations: LocalOrderViolation[] = [];
  selectedPlugins.forEach((consumer, consumerIdx) => {
    for (const rule of consumer.consumes ?? []) {
      const producerIdx = positionById.get(rule.from_plugin);
      if (producerIdx !== undefined && producerIdx >= consumerIdx) {
        violations.push({
          consumerId: consumer.id,
          consumerName: consumer.name,
          producerId: rule.from_plugin,
          producerName: nameById.get(rule.from_plugin) ?? rule.from_plugin,
          artifact: rule.artifact,
        });
      }
    }
  });
  return violations;
}

/**
 * Fixes dependency ordering across `orderedIds` while preserving unrelated relative positions.
 * When `addMissingProducers` is true, also selects missing enabled upstream producers.
 */
export function applyFixOrder(
  orderedIds: readonly string[],
  selectedIds: readonly string[],
  enabledPlugins: readonly PluginSummary[],
  addMissingProducers: boolean,
): { orderedIds: string[]; selectedIds: string[] } {
  const ordered = resolveOrderedPlugins(enabledPlugins, orderedIds);
  const byId = new Map(ordered.map((plugin) => [plugin.id, plugin]));
  const nextSelected = new Set(selectedIds.filter((id) => byId.has(id)));

  if (addMissingProducers) {
    const queue = [...nextSelected];
    while (queue.length > 0) {
      const id = queue.shift()!;
      const plugin = byId.get(id);
      if (!plugin) continue;
      for (const rule of plugin.consumes ?? []) {
        if (byId.has(rule.from_plugin) && !nextSelected.has(rule.from_plugin)) {
          nextSelected.add(rule.from_plugin);
          queue.push(rule.from_plugin);
        }
      }
    }
  }

  const fixedPlugins = topologicalOrder(
    ordered,
    ordered.map((_, idx) => idx),
  );
  const fixedOrderedIds = fixedPlugins.map((plugin) => plugin.id);
  const fixedSelectedIds = fixedOrderedIds.filter((id) => nextSelected.has(id));
  return { orderedIds: fixedOrderedIds, selectedIds: fixedSelectedIds };
}

/** Loads the persisted batch plugin ID order from `localStorage`, returning `[]` if unavailable. */
export function loadSavedPluginOrder(): string[] {
  try {
    if (typeof localStorage === "undefined") return [];
    const raw = localStorage.getItem(BATCH_ORDER_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((item): item is string => typeof item === "string")
      : [];
  } catch {
    return [];
  }
}

/** Persists `ids` into `localStorage` best-effort so user batch order survives dialog reopens. */
export function savePluginOrder(ids: readonly string[]): void {
  try {
    if (typeof localStorage === "undefined") return;
    localStorage.setItem(BATCH_ORDER_STORAGE_KEY, JSON.stringify(ids));
  } catch {
    // Storage quota/availability errors must never block batch execution.
  }
}

/** Computes analysable/skipped image counts for the currently selected scope mode. */
export function computeTargetCounts(
  scopeMode: BatchScopeMode,
  projectCounts: ImageCounts,
  sessionCounts: ImageCounts,
  selectedImage: StoredImage | null,
  resolvedSingleImage: StoredImage | null,
): ImageCounts {
  if (scopeMode === "project") return projectCounts;
  if (scopeMode === "session") return sessionCounts;
  if (!selectedImage) return { total: 0, analysable: 0, skippedDngs: 0 };
  return resolvedSingleImage
    ? { total: 1, analysable: 1, skippedDngs: 0 }
    : { total: 1, analysable: 0, skippedDngs: isStandaloneDng(selectedImage) ? 1 : 0 };
}

/** Derives a canonical MIME type from a stored image row. */
export function mimeTypeOf(image: StoredImage): string {
  const format = (image.format ?? "").toLowerCase();
  const ext = fileNameOf(image.filePath).split(".").pop()?.toLowerCase() ?? "";
  if (format === "png" || ext === "png") return "image/png";
  if (format === "tiff" || format === "tif" || ext === "tiff" || ext === "tif") {
    return "image/tiff";
  }
  if (format === "webp" || ext === "webp") return "image/webp";
  return "image/jpeg";
}

/** Builds a `BatchTargetScope` payload when required identifiers are chosen. */
export function buildBatchScope(
  mode: BatchScopeMode,
  projectId: string,
  sessionId: string,
  imageId: string,
): BatchTargetScope | null {
  if (mode === "project") {
    return projectId ? { kind: "project", project_id: projectId } : null;
  }
  if (mode === "session") {
    return sessionId ? { kind: "session", session_id: sessionId } : null;
  }
  return imageId ? { kind: "image", image_id: imageId } : null;
}

/**
 * Resolves the concrete RGB image target for single-image parameter override
 * execution (resolving a paired DNG to its same-stem JPEG sibling when present).
 */
export function resolveExecutableSingleImage(
  image: StoredImage,
  sessionImages: readonly StoredImage[],
): StoredImage | null {
  if (isAnalysableRgbImage(image)) return image;
  if (isDngImage(image) && image.rawSiblingId) {
    const sibling = sessionImages.find((candidate) => candidate.id === image.rawSiblingId);
    if (sibling && isAnalysableRgbImage(sibling)) return sibling;
  }
  return null;
}
