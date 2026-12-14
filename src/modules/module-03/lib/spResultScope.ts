/**
 * Pure functional helpers (zero I/O, zero `for`, zero `let`) for project-scoped
 * Spatial Result isolation (`project_id`) in Module 03.
 */

/** Trims whitespace on `projectId` and converts empty strings to `null`. Pure. */
export function normalizeProjectId(raw?: string | null): string | null {
  const trimmed = raw?.trim();
  return trimmed && trimmed.length > 0 ? trimmed : null;
}

/**
 * Returns `true` only when `entityProjectId` exactly matches `activeProjectId`
 * (both non-empty). Used as a strict guard on real-time `spatial_result:saved` events
 * so results from other projects or legacy `null` rows never leak into the active/new project. Pure.
 */
export function matchesActiveProject(
  entityProjectId: string | null | undefined,
  activeProjectId: string | null | undefined,
): boolean {
  const active = normalizeProjectId(activeProjectId);
  const owner = normalizeProjectId(entityProjectId);
  return active !== null && owner !== null && active === owner;
}

/**
 * Defense-in-depth pure filter: filters a collection of spatial results (both `LayerPayload`
 * and `SpatialResultSummary`) so only entities owned by `activeProjectId` pass through. Pure.
 */
export function filterSpatialResultsForProject<T extends { project_id?: string | null }>(
  items: ReadonlyArray<T>,
  activeProjectId: string | null | undefined,
): T[] {
  const active = normalizeProjectId(activeProjectId);
  if (!active) return [];
  return items.filter((item) => matchesActiveProject(item.project_id, active));
}
