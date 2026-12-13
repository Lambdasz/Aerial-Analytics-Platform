import { ANNOTATION_SESSION_LAYER_PREFIX, AOI_SESSION_LAYER_PREFIX } from "../config/mapConfig";
import { ANNOTATIONS_LAYER_ID, AOI_LAYER_ID } from "./layerOrder";
import type { AoiFeature } from "../types/aoi";
import type { AnnotationFeature, LayerState } from "../types/layer";
import type { SessionPhotoSummary, SessionSelection } from "../types/session";

export interface EntityCreateScope {
  projectId: string | null;
  sessionId: string | null;
}

export interface ScopedEntityQuery {
  projectId: string | null;
  sessionId: string | null;
  projectLevelOnly: boolean;
  includeArchived: boolean;
}

/** Canonical `layer_id` untuk grup AOI milik sesi tertentu. Pure. */
export function aoiSessionLayerId(sessionId: string): string {
  return `${AOI_SESSION_LAYER_PREFIX}${sessionId}`;
}

/** Mengekstrak `session_id` dari `layer_id` AOI per sesi, atau `null` bila bukan. Pure. */
export function parseAoiSessionLayerId(layerId: string): string | null {
  if (!layerId.startsWith(AOI_SESSION_LAYER_PREFIX)) return null;
  const id = layerId.slice(AOI_SESSION_LAYER_PREFIX.length).trim();
  return id.length > 0 ? id : null;
}

/** Canonical `layer_id` untuk grup Anotasi milik sesi tertentu. Pure. */
export function annotationSessionLayerId(sessionId: string): string {
  return `${ANNOTATION_SESSION_LAYER_PREFIX}${sessionId}`;
}

/** Mengekstrak `session_id` dari `layer_id` Anotasi per sesi, atau `null` bila bukan. Pure. */
export function parseAnnotationSessionLayerId(layerId: string): string | null {
  if (!layerId.startsWith(ANNOTATION_SESSION_LAYER_PREFIX)) return null;
  const id = layerId.slice(ANNOTATION_SESSION_LAYER_PREFIX.length).trim();
  return id.length > 0 ? id : null;
}

/** Menentukan `layer_id` kartu Layer List untuk satu fitur AOI. Pure. */
export function aoiLayerIdForFeature(aoi: AoiFeature): string {
  const sid = aoi.properties.session_id?.trim();
  return sid ? aoiSessionLayerId(sid) : AOI_LAYER_ID;
}

/** Menentukan `layer_id` kartu Layer List untuk satu fitur Anotasi. Pure. */
export function annotationLayerIdForFeature(annotation: AnnotationFeature): string {
  const sid = annotation.session_id?.trim();
  return sid ? annotationSessionLayerId(sid) : ANNOTATIONS_LAYER_ID;
}

/**
 * Menentukan `(projectId, sessionId)` target secara deterministik saat user membuat
 * AOI baru atau Anotasi baru, mengikuti pilihan aktif pada `FlightSessionSelector`. Pure.
 */
export function resolveScopeForNewFeature(
  activeProjectId: string | null,
  selection: SessionSelection,
  defaultSessionId: string | null,
  sessions: ReadonlyArray<SessionPhotoSummary>,
): EntityCreateScope {
  const projectId = activeProjectId?.trim() || null;
  if (!projectId) {
    return { projectId: null, sessionId: null };
  }

  if (selection.type === "session") {
    return { projectId, sessionId: selection.sessionId.trim() || null };
  }

  if (selection.type === "all") {
    const fallbackSid = defaultSessionId?.trim() || sessions[0]?.session_id?.trim() || null;
    return { projectId, sessionId: fallbackSid };
  }

  // selection.type === "none": entitas dibuat di level proyek (mis. di atas Orthomosaic)
  return { projectId, sessionId: null };
}

/**
 * Membangun parameter query IPC untuk `get_saved_aois` & `get_saved_annotations`
 * dari `(activeProjectId, selection)`. Pure.
 */
export function buildScopedQueryParams(
  activeProjectId: string | null,
  selection: SessionSelection,
): ScopedEntityQuery {
  const projectId = activeProjectId?.trim() || null;
  if (!projectId) {
    return {
      projectId: null,
      sessionId: null,
      projectLevelOnly: false,
      includeArchived: false,
    };
  }

  if (selection.type === "session") {
    return {
      projectId,
      sessionId: selection.sessionId.trim() || null,
      projectLevelOnly: false,
      includeArchived: false,
    };
  }

  if (selection.type === "none") {
    return {
      projectId,
      sessionId: null,
      projectLevelOnly: true,
      includeArchived: false,
    };
  }

  return {
    projectId,
    sessionId: null,
    projectLevelOnly: false,
    includeArchived: false,
  };
}

/**
 * Mengecek apakah sebuah fitur dengan `(entityProjectId, entitySessionId)` cocok dengan
 * scope aktif di Map Explorer (dipakai untuk event real-time `aoi:saved`). Pure.
 */
export function matchesActiveEntityScope(
  entityProjectId: string | null | undefined,
  entitySessionId: string | null | undefined,
  activeProjectId: string | null,
  selection: SessionSelection,
): boolean {
  const activePid = activeProjectId?.trim() || null;
  if (!activePid) return false;
  const ownerPid = entityProjectId?.trim() || null;
  if (ownerPid !== activePid) return false;

  const ownerSid = entitySessionId?.trim() || null;
  if (selection.type === "none") {
    return ownerSid === null;
  }
  if (selection.type === "session") {
    return ownerSid === (selection.sessionId.trim() || null);
  }
  return true;
}

/** Mengelompokkan array AOI ke `Map<layerId, AoiFeature[]>` tanpa mutasi indeks imperatif. Pure. */
export function groupAoisByLayerId(aois: ReadonlyArray<AoiFeature>): Map<string, AoiFeature[]> {
  return aois.reduce((grouped, aoi) => {
    const key = aoiLayerIdForFeature(aoi);
    const bucket = grouped.get(key);
    if (bucket) {
      bucket.push(aoi);
    } else {
      grouped.set(key, [aoi]);
    }
    return grouped;
  }, new Map<string, AoiFeature[]>());
}

/** Mengelompokkan array Anotasi ke `Map<layerId, AnnotationFeature[]>`. Pure. */
export function groupAnnotationsByLayerId(
  annotations: ReadonlyArray<AnnotationFeature>,
): Map<string, AnnotationFeature[]> {
  return annotations.reduce((grouped, ann) => {
    const key = annotationLayerIdForFeature(ann);
    const bucket = grouped.get(key);
    if (bucket) {
      bucket.push(ann);
    } else {
      grouped.set(key, [ann]);
    }
    return grouped;
  }, new Map<string, AnnotationFeature[]>());
}

function buildSessionNameMap(
  sessions: ReadonlyArray<SessionPhotoSummary>,
): ReadonlyMap<string, string> {
  return new Map(sessions.map((session) => [session.session_id, session.name]));
}

/**
 * Membentuk daftar `LayerState` dinamis per sesi untuk AOI (plus bucket `aoi_polygons`
 * bila terdapat AOI project-level tanpa `session_id`). Menjamin **0 ghost layers**. Pure.
 */
export function buildAoiSessionLayerStates(
  aois: ReadonlyArray<AoiFeature>,
  sessions: ReadonlyArray<SessionPhotoSummary>,
  activeProjectId: string | null,
  formatSessionLayerName: (sessionName: string) => string,
  projectLevelTitle: string,
): LayerState[] {
  if (aois.length === 0) return [];

  const grouped = groupAoisByLayerId(aois);
  const nameBySessionId = buildSessionNameMap(sessions);

  const orderedSessionKeys = sessions
    .map((s) => aoiSessionLayerId(s.session_id))
    .filter((key) => grouped.has(key));

  const extraKeys = Array.from(grouped.keys()).filter(
    (key) => key !== AOI_LAYER_ID && !orderedSessionKeys.includes(key),
  );

  const allKeys = [
    ...orderedSessionKeys,
    ...extraKeys,
    ...(grouped.has(AOI_LAYER_ID) ? [AOI_LAYER_ID] : []),
  ];

  return allKeys.map((layerId) => {
    const sid = parseAoiSessionLayerId(layerId);
    const sessionName = sid ? (nameBySessionId.get(sid) ?? sid) : null;
    return {
      layer_id: layerId,
      layer_name: sessionName ? formatSessionLayerName(sessionName) : projectLevelTitle,
      category: "aoi",
      is_visible: true,
      opacity: 1.0,
      z_index: 10,
      source_type: "aoi",
      source_id: sid ?? AOI_LAYER_ID,
      project_id: activeProjectId,
      session_id: sid,
    };
  });
}

/**
 * Membentuk daftar `LayerState` dinamis per sesi untuk Anotasi Spasial (plus bucket
 * `spatial_annotations` bila terdapat anotasi project-level). Menjamin **0 ghost layers**. Pure.
 */
export function buildAnnotationSessionLayerStates(
  annotations: ReadonlyArray<AnnotationFeature>,
  sessions: ReadonlyArray<SessionPhotoSummary>,
  activeProjectId: string | null,
  formatSessionLayerName: (sessionName: string) => string,
  projectLevelTitle: string,
): LayerState[] {
  if (annotations.length === 0) return [];

  const grouped = groupAnnotationsByLayerId(annotations);
  const nameBySessionId = buildSessionNameMap(sessions);

  const orderedSessionKeys = sessions
    .map((s) => annotationSessionLayerId(s.session_id))
    .filter((key) => grouped.has(key));

  const extraKeys = Array.from(grouped.keys()).filter(
    (key) => key !== ANNOTATIONS_LAYER_ID && !orderedSessionKeys.includes(key),
  );

  const allKeys = [
    ...orderedSessionKeys,
    ...extraKeys,
    ...(grouped.has(ANNOTATIONS_LAYER_ID) ? [ANNOTATIONS_LAYER_ID] : []),
  ];

  return allKeys.map((layerId) => {
    const sid = parseAnnotationSessionLayerId(layerId);
    const sessionName = sid ? (nameBySessionId.get(sid) ?? sid) : null;
    return {
      layer_id: layerId,
      layer_name: sessionName ? formatSessionLayerName(sessionName) : projectLevelTitle,
      category: "annotation",
      is_visible: true,
      opacity: 1.0,
      z_index: 10,
      source_type: "annotation",
      source_id: sid ?? ANNOTATIONS_LAYER_ID,
      project_id: activeProjectId,
      session_id: sid,
    };
  });
}
