import { FLIGHT_SESSION_LAYER_PREFIX } from "../config/mapConfig";
import type { LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { SessionPhotoSummary } from "../types/session";
import type { StoredImageMetadata } from "../types/storage";

const SESSION_ACCENT_PALETTE = [
  "#0ea5e9",
  "#10b981",
  "#f59e0b",
  "#8b5cf6",
  "#ec4899",
  "#14b8a6",
] as const;

/** Canonical `layer_id` for a session flight-photo layer. Pure. */
export function flightSessionLayerId(sessionId: string): string {
  return `${FLIGHT_SESSION_LAYER_PREFIX}${sessionId}`;
}

/** Extracts `session_id` from a flight-session `layer_id`, or `null` for other layer kinds. Pure. */
export function parseFlightSessionLayerId(layerId: string): string | null {
  if (!layerId.startsWith(FLIGHT_SESSION_LAYER_PREFIX)) return null;
  const id = layerId.slice(FLIGHT_SESSION_LAYER_PREFIX.length);
  return id.length > 0 ? id : null;
}

/** Deterministic accent color for a session card dot based on its `sessionId`. Pure. */
export function sessionAccentColor(sessionId: string): string {
  const hash = Array.from(sessionId).reduce((acc, ch) => (acc * 31 + ch.charCodeAt(0)) >>> 0, 0);
  return SESSION_ACCENT_PALETTE[hash % SESSION_ACCENT_PALETTE.length];
}

/** Groups flat `markers` by their `session_id` while preserving input order. Pure. */
export function groupMarkersBySession(
  markers: ReadonlyArray<DroneImageMetadata>,
): Map<string, DroneImageMetadata[]> {
  return markers.reduce((grouped, marker) => {
    const sid = marker.session_id;
    if (!sid) return grouped;
    const bucket = grouped.get(sid);
    if (bucket) {
      bucket.push(marker);
    } else {
      grouped.set(sid, [marker]);
    }
    return grouped;
  }, new Map<string, DroneImageMetadata[]>());
}

/** One flight session's photos in the Gallery, under the session's name. */
export interface GallerySessionGroup {
  /** `null` for photos whose session is not an active session of the project. */
  sessionId: string | null;
  /** The session's name, or `null` for the group of photos without a known session. */
  name: string | null;
  markers: DroneImageMetadata[];
}

/**
 * Groups the Gallery's flight photos by session, in the order of `sessions`
 * (newest first from Module 1), each under its session name. Sessions without
 * photos are left out; photos of an unknown session come last in one
 * unnamed group. Photo order within a session is kept. Pure.
 */
export function groupGalleryPhotosBySession(
  markers: ReadonlyArray<DroneImageMetadata>,
  sessions: ReadonlyArray<SessionPhotoSummary>,
): GallerySessionGroup[] {
  const knownIds = new Set(sessions.map((session) => session.session_id));
  const named = sessions.map((session) => ({
    sessionId: session.session_id,
    name: session.name,
    markers: markers.filter((marker) => marker.session_id === session.session_id),
  }));
  const unknown = {
    sessionId: null,
    name: null,
    markers: markers.filter((marker) => !marker.session_id || !knownIds.has(marker.session_id)),
  };
  return [...named, unknown].filter((group) => group.markers.length > 0);
}

/**
 * Builds dynamic per-session `LayerState` entries ONLY for sessions that actually have
 * at least one loaded photo — guaranteeing zero ghost layers when empty or `None`. Pure.
 */
export function buildSessionLayerStates(
  activeSessions: ReadonlyArray<SessionPhotoSummary>,
  markersBySession: ReadonlyMap<string, ReadonlyArray<DroneImageMetadata>>,
  savedModes: Readonly<Record<string, boolean>> = {},
  savedOpacities: Readonly<Record<string, number>> = {},
  defaultSessionId?: string | null,
): LayerState[] {
  const populated = activeSessions.filter(
    (session) => (markersBySession.get(session.session_id)?.length ?? 0) > 0,
  );
  const isSingle = populated.length === 1;

  return populated.map((session, index) => {
    const layerId = flightSessionLayerId(session.session_id);
    const savedVisible = savedModes[layerId] ?? savedModes[session.session_id];
    const defaultVisible =
      isSingle || !defaultSessionId || session.session_id === defaultSessionId || index === 0;
    const isVisible = savedVisible !== undefined ? savedVisible : defaultVisible;
    const savedOpacity = savedOpacities[layerId] ?? savedOpacities[session.session_id];
    const opacity = savedOpacity !== undefined ? savedOpacity : 0.75;

    return {
      layer_id: layerId,
      layer_name: session.name,
      category: "image_overlay",
      is_visible: isVisible,
      opacity,
      z_index: 12,
      source_type: "session_images",
      source_id: session.session_id,
      project_id: session.project_id,
      session_id: session.session_id,
    };
  });
}

/**
 * Combines individually hidden photo IDs with every photo belonging to a session
 * whose layer card is currently toggled OFF — keeping AOI imagery matching accurate. Pure.
 */
export function computeEffectiveHiddenPhotoIds(
  markers: ReadonlyArray<DroneImageMetadata>,
  layers: ReadonlyArray<LayerState>,
  hiddenPhotoIds: ReadonlySet<string>,
): ReadonlySet<string> {
  const offSessionIds = new Set(
    layers
      .filter((layer) => !layer.is_visible)
      .map((layer) => parseFlightSessionLayerId(layer.layer_id))
      .filter((sid): sid is string => Boolean(sid)),
  );

  if (offSessionIds.size === 0) {
    return hiddenPhotoIds;
  }

  const hiddenByOffSessions = markers
    .filter((marker) => Boolean(marker.session_id && offSessionIds.has(marker.session_id)))
    .map((marker) => marker.image_id);

  return new Set<string>([...hiddenPhotoIds, ...hiddenByOffSessions]);
}

/** Case-insensitive filename filter for a session's per-photo sublist. Pure. */
export function filterSessionPhotos(
  photos: ReadonlyArray<DroneImageMetadata>,
  query: string,
): DroneImageMetadata[] {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) return [...photos];
  return photos.filter((photo) => photo.file_name.toLowerCase().includes(trimmed));
}

/**
 * Defense-in-depth pure filter ensuring only orthomosaics owned by `activeProjectId`
 * (or non-ortho raster result items) pass through on project switches. Pure.
 */
export function filterOrthosForProject(
  orthos: ReadonlyArray<StoredImageMetadata>,
  activeProjectId: string | null,
): StoredImageMetadata[] {
  if (!activeProjectId) {
    return orthos.filter((item) => item.category === "raster");
  }
  return orthos.filter((item) => item.category === "raster" || item.project_id === activeProjectId);
}
