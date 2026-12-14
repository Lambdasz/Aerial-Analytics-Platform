import type { TFunction } from "../../../lib/i18n";
import type {
  ProjectPhotoSessionsSummary,
  SessionPhotoSummary,
  SessionSelection,
} from "../types/session";

export const SESSION_SELECTION_STORAGE_KEY = "aap_map_session_selection";

/**
 * Resolves the effective session selection for the active project:
 * - Honors a saved selection if it is still valid against `summary.active_sessions`
 *   (archived or deleted sessions are rejected automatically).
 * - Defaults to the newest populated active session (`summary.default_session_id`),
 *   or `{ type: "none" }` when no active session has geotagged photos. Pure.
 */
export function resolveSessionSelection(
  summary: ProjectPhotoSessionsSummary,
  saved: SessionSelection | null,
): SessionSelection {
  const activeIds = new Set(summary.active_sessions.map((s) => s.session_id));
  const hasAnyPopulated = summary.active_sessions.some((s) => s.geotagged_photo_count > 0);

  if (saved) {
    if (saved.type === "none") {
      return { type: "none" };
    }
    if (saved.type === "all") {
      return hasAnyPopulated ? { type: "all" } : { type: "none" };
    }
    if (saved.type === "session" && activeIds.has(saved.sessionId)) {
      return saved;
    }
  }

  if (summary.default_session_id && activeIds.has(summary.default_session_id)) {
    return { type: "session", sessionId: summary.default_session_id };
  }

  return { type: "none" };
}

/**
 * Produces a deterministic scope key representing `(projectId, selection)` so
 * `hiddenPhotoIds` and `AutoCenterOnImages` reset cleanly on every scope transition. Pure.
 */
export function buildSessionScopeKey(
  projectId: string | null,
  selection: SessionSelection,
): string {
  const pid = projectId ?? "";
  if (selection.type === "none") return `${pid}:none`;
  if (selection.type === "all") return `${pid}:all`;
  return `${pid}:session:${selection.sessionId}`;
}

/**
 * Encodes a `SessionSelection` into a `<select>` option value. Pure.
 */
export function encodeSessionSelectionValue(selection: SessionSelection): string {
  if (selection.type === "none") return "__none__";
  if (selection.type === "all") return "__all__";
  return selection.sessionId;
}

/**
 * Decodes a `<select>` option value back into a `SessionSelection`. Pure.
 */
export function decodeSessionSelectionValue(value: string): SessionSelection {
  if (value === "__none__" || !value) return { type: "none" };
  if (value === "__all__") return { type: "all" };
  return { type: "session", sessionId: value };
}

/**
 * Formats the option label for one active session in the Session Selector dropdown. Pure.
 */
export function formatSessionOptionLabel(
  session: SessionPhotoSummary,
  isLatest: boolean,
  t: TFunction,
): string {
  const base = t("m03.session.optionLabel", {
    name: session.name,
    count: session.geotagged_photo_count,
  });
  return isLatest ? `${base} · ${t("m03.session.latestTag")}` : base;
}

/** Reads the saved `SessionSelection` for `projectId` from `localStorage`. */
export function readSavedSessionSelection(projectId: string | null): SessionSelection | null {
  if (!projectId) return null;
  try {
    const raw = window.localStorage.getItem(SESSION_SELECTION_STORAGE_KEY);
    if (!raw) return null;
    const map = JSON.parse(raw) as Record<string, unknown>;
    const entry = map?.[projectId];
    if (!entry || typeof entry !== "object" || !("type" in entry)) return null;
    const typed = entry as { type?: unknown; sessionId?: unknown };
    if (typed.type === "none") return { type: "none" };
    if (typed.type === "all") return { type: "all" };
    if (typed.type === "session" && typeof typed.sessionId === "string" && typed.sessionId) {
      return { type: "session", sessionId: typed.sessionId };
    }
    return null;
  } catch {
    return null;
  }
}

/** Persists `selection` for `projectId` in `localStorage` without clobbering other projects. */
export function writeSavedSessionSelection(
  projectId: string | null,
  selection: SessionSelection,
): void {
  if (!projectId) return;
  try {
    const raw = window.localStorage.getItem(SESSION_SELECTION_STORAGE_KEY);
    const map: Record<string, SessionSelection> = raw
      ? (JSON.parse(raw) as Record<string, SessionSelection>)
      : {};
    map[projectId] = selection;
    window.localStorage.setItem(SESSION_SELECTION_STORAGE_KEY, JSON.stringify(map));
  } catch {
    // Ignore storage write errors (private mode / quota)
  }
}
