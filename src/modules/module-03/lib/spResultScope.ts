/**
 * Helper fungsional murni (zero I/O, zero `for`, zero `let`) untuk isolasi
 * Spatial Result berbasis proyek (`project_id`) di Modul 03.
 */

/** Memangkas whitespace pada `projectId` dan mengubah string kosong menjadi `null`. Pure. */
export function normalizeProjectId(raw?: string | null): string | null {
  const trimmed = raw?.trim();
  return trimmed && trimmed.length > 0 ? trimmed : null;
}

/**
 * Mengembalikan `true` hanya apabila `entityProjectId` cocok persis dengan `activeProjectId`
 * (keduanya non-kosong). Digunakan sebagai guard ketat pada event real-time `spatial_result:saved`
 * agar hasil dari proyek lain atau baris legacy `null` tidak bocor ke proyek aktif/baru. Pure.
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
 * Defense-in-depth pure filter: menyaring koleksi hasil spasial (baik `LayerPayload`
 * maupun `SpatialResultSummary`) sehingga hanya entitas milik `activeProjectId` yang lolos. Pure.
 */
export function filterSpatialResultsForProject<T extends { project_id?: string | null }>(
  items: ReadonlyArray<T>,
  activeProjectId: string | null | undefined,
): T[] {
  const active = normalizeProjectId(activeProjectId);
  if (!active) return [];
  return items.filter((item) => matchesActiveProject(item.project_id, active));
}
