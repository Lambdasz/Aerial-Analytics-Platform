import { useState, useEffect, useContext, useMemo, useCallback } from "react";
import { isTauri } from "@tauri-apps/api/core";
import type { DroneImageMetadata } from "../types/marker";
import type {
  ProjectPhotoSessionsSummary,
  SessionPhotoSummary,
  SessionSelection,
} from "../types/session";
import { getProjectImageMarkers, getProjectPhotoSessions } from "../services/api";
import {
  buildSessionScopeKey,
  readSavedSessionSelection,
  resolveSessionSelection,
  writeSavedSessionSelection,
} from "../lib/sessionSelection";
import { groupMarkersBySession } from "../lib/sessionLayers";
import { CurrentProjectContext } from "../../../shell/currentProject";

const PROJECT_KEY = "m1_last_project_id";

/**
 * Reads the module-01 selected project id (stored as a full Project JSON
 * under `m1_last_project_id`; plain-uuid strings tolerated).
 */
export function readSavedProjectId(): string | null {
  try {
    const raw = window.localStorage.getItem(PROJECT_KEY);
    if (!raw) return null;
    try {
      const parsed = JSON.parse(raw) as unknown;
      if (typeof parsed === "string") return parsed;
      if (parsed && typeof parsed === "object" && "id" in parsed) {
        const id = (parsed as { id?: unknown }).id;
        if (typeof id === "string" && id) return id;
      }
      return null;
    } catch {
      return raw.includes("-") ? raw : null;
    }
  } catch {
    return null;
  }
}

const EMPTY_SUMMARY: ProjectPhotoSessionsSummary = {
  project_id: null,
  active_sessions: [],
  archived_session_count: 0,
  default_session_id: null,
};

/**
 * Single source of truth for active-project flight sessions and photo markers
 * (map + layers + gallery + AOI matching).
 *
 * - Automatically loads active sessions via `get_project_photo_sessions` (hiding `archived`).
 * - Defaults to the newest active populated session (or `none` when empty).
 * - Re-fetches photos whenever the active project or user's session selection changes.
 */
export const useSessionImageMarkers = () => {
  const projectCtx = useContext(CurrentProjectContext);
  const activeProjectId = projectCtx ? projectCtx.currentProjectId : readSavedProjectId();
  const activeProjectName = projectCtx?.currentProject?.name ?? null;

  const [summary, setSummary] = useState<ProjectPhotoSessionsSummary>(EMPTY_SUMMARY);
  const [selection, setSelectionState] = useState<SessionSelection>({ type: "none" });
  const [isSummaryReady, setIsSummaryReady] = useState(false);
  const [markers, setMarkers] = useState<ReadonlyArray<DroneImageMetadata>>([]);
  const [isLoading, setIsLoading] = useState(true);

  // Step 1: Load active session list whenever the active project changes
  useEffect(() => {
    let cancelled = false;
    queueMicrotask(() => {
      if (!cancelled) {
        setIsLoading(true);
        setIsSummaryReady(false);
        setMarkers([]);
      }
    });

    if (!isTauri() || !activeProjectId) {
      queueMicrotask(() => {
        if (!cancelled) {
          setSummary({ ...EMPTY_SUMMARY, project_id: activeProjectId });
          setSelectionState({ type: "none" });
          setIsSummaryReady(true);
          setIsLoading(false);
        }
      });
      return () => {
        cancelled = true;
      };
    }

    getProjectPhotoSessions(activeProjectId)
      .then((loaded) => {
        if (cancelled) return;
        const saved = readSavedSessionSelection(activeProjectId);
        const resolved = resolveSessionSelection(loaded, saved);
        setSummary(loaded);
        setSelectionState(resolved);
        setIsSummaryReady(true);
      })
      .catch((err) => {
        console.warn("Project photo sessions skipped:", err);
        if (cancelled) return;
        setSummary({ ...EMPTY_SUMMARY, project_id: activeProjectId });
        setSelectionState({ type: "none" });
        setIsSummaryReady(true);
        setIsLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [activeProjectId]);

  // Step 2: Load geotagged photos matching the current `(activeProjectId, selection)`
  useEffect(() => {
    if (!isSummaryReady) return;
    let cancelled = false;

    if (!isTauri() || !activeProjectId || selection.type === "none") {
      queueMicrotask(() => {
        if (!cancelled) {
          setMarkers([]);
          setIsLoading(false);
        }
      });
      return () => {
        cancelled = true;
      };
    }

    queueMicrotask(() => {
      if (!cancelled) setIsLoading(true);
    });

    const query =
      selection.type === "session"
        ? {
            projectId: activeProjectId,
            sessionId: selection.sessionId,
            latestPopulatedSessionOnly: false,
            includeArchived: false,
          }
        : {
            projectId: activeProjectId,
            latestPopulatedSessionOnly: false,
            includeArchived: false,
          };

    getProjectImageMarkers(query)
      .then((data) => {
        if (!cancelled) setMarkers(data);
      })
      .catch((err) => {
        console.warn("Session image markers skipped:", err);
        if (!cancelled) setMarkers([]);
      })
      .finally(() => {
        if (!cancelled) setIsLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [activeProjectId, selection, isSummaryReady]);

  const setSelection = useCallback(
    (next: SessionSelection) => {
      setSelectionState(next);
      writeSavedSessionSelection(activeProjectId, next);
    },
    [activeProjectId],
  );

  const sessions: ReadonlyArray<SessionPhotoSummary> = summary.active_sessions;
  const archivedSessionCount = summary.archived_session_count;
  const defaultSessionId = summary.default_session_id ?? null;

  const markersBySession = useMemo(() => groupMarkersBySession(markers), [markers]);
  const activeSessionId =
    selection.type === "session" ? selection.sessionId : (markers[0]?.session_id ?? null);
  const scopeKey = buildSessionScopeKey(activeProjectId, selection);

  return {
    markers,
    markersBySession,
    sessions,
    archivedSessionCount,
    defaultSessionId,
    selection,
    setSelection,
    isLoading,
    activeProjectId,
    activeProjectName,
    activeSessionId,
    scopeKey,
  };
};
