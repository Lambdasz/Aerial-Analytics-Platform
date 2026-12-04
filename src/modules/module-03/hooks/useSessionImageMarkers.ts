import { useState, useEffect, useContext } from "react";
import { isTauri } from "@tauri-apps/api/core";
import type { DroneImageMetadata } from "../types/marker";
import { getProjectImageMarkers } from "../services/api";
import { CurrentProjectContext } from "../../../shell/currentProject";

const PROJECT_KEY = "m1_last_project_id";

/**
 * Reads the module-01 selected project id (stored as a full Project JSON
 * under `m1_last_project_id`; plain-uuid strings tolerated).
 */
function readSavedProjectId(): string | null {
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

/**
 * Fetches geotagged images of the newest populated session for the given
 * (or newest available) project via Module 3's unified `get_photos` command.
 * Silent empty result without Tauri / data.
 */
export async function fetchSessionImageMarkers(
  projectId?: string | null,
): Promise<DroneImageMetadata[]> {
  if (!isTauri()) return [];
  const resolvedProjectId = projectId ?? readSavedProjectId();
  return getProjectImageMarkers({
    projectId: resolvedProjectId,
    latestPopulatedSessionOnly: true,
  });
}

/**
 * Single source of truth for session photo markers (map + gallery + layer list).
 * Re-fetches automatically whenever the globally active project changes while
 * staying safe when `<MapExplorer />` is rendered standalone outside `AppShell`.
 */
export const useSessionImageMarkers = () => {
  const projectCtx = useContext(CurrentProjectContext);
  const activeProjectId = projectCtx ? projectCtx.currentProjectId : readSavedProjectId();

  const [markers, setMarkers] = useState<ReadonlyArray<DroneImageMetadata>>([]);
  const [isLoading, setIsLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    queueMicrotask(() => {
      if (!cancelled) setIsLoading(true);
    });
    fetchSessionImageMarkers(activeProjectId)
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
  }, [activeProjectId]);

  const activeSessionId = markers[0]?.session_id ?? null;
  const scopeKey = `${activeProjectId ?? ""}:${activeSessionId ?? ""}`;

  return { markers, isLoading, activeProjectId, activeSessionId, scopeKey };
};
