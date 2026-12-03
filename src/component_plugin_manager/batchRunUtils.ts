import type { StoredImage } from "../modules/module-01/sessionCommands";
import type { BatchTargetScope, PluginSummary } from "../types/plugin";

export type BatchScopeMode = "project" | "session" | "image";

export interface ImageCounts {
  total: number;
  analysable: number;
  skippedDngs: number;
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

/** Immutably toggles `pluginId` inside the selected plugin ID list. */
export function togglePluginSelection(selectedIds: readonly string[], pluginId: string): string[] {
  return selectedIds.includes(pluginId)
    ? selectedIds.filter((id) => id !== pluginId)
    : [...selectedIds, pluginId];
}

/** Resolves the ordered subset of currently enabled plugins chosen for this run. */
export function resolveSelectedPlugins(
  enabledPlugins: readonly PluginSummary[],
  selectedIds: readonly string[],
): readonly PluginSummary[] {
  const chosen = new Set(selectedIds);
  return enabledPlugins.filter((plugin) => chosen.has(plugin.id));
}

/**
 * Produces the IPC `pluginIds` field: `undefined` when every enabled plugin is
 * selected, or the explicit ID list when running 1 plugin or a chosen subset.
 */
export function batchPluginIdsPayload(
  enabledPlugins: readonly PluginSummary[],
  selectedPlugins: readonly PluginSummary[],
): string[] | undefined {
  return selectedPlugins.length === enabledPlugins.length
    ? undefined
    : selectedPlugins.map((plugin) => plugin.id);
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
