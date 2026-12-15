import { useState, useEffect } from "react";
import { getSavedAois } from "../services/api";
import { buildScopedQueryParams, matchesActiveEntityScope } from "../lib/sessionOverlays";
import type { AoiFeature } from "../types/aoi";
import type { SessionSelection } from "../types/session";

interface UseSavedAoisOptions {
  /** Active project ID from Module 1 — isolates the AOI list per project. */
  activeProjectId?: string | null;
  /** Active session selection from `useSessionImageMarkers` (all active sessions, or none). */
  selection?: SessionSelection;
}

const DEFAULT_SELECTION: SessionSelection = { type: "all" };

export function useSavedAois({
  activeProjectId = null,
  selection = DEFAULT_SELECTION,
}: UseSavedAoisOptions = {}) {
  const [savedAois, setSavedAois] = useState<AoiFeature[]>([]);
  const [isLoadingAois, setIsLoadingAois] = useState(true);

  const selectionType = selection.type;
  const selectionSessionId = selection.type === "session" ? selection.sessionId : null;

  useEffect(() => {
    // Technical reason for `let`: the React useEffect cleanup callback must cancel state
    // updates from the Tauri invoke() Promise when the scope changes or the component unmounts.
    let cancelled = false;
    const effectiveSelection: SessionSelection =
      selectionType === "session" && selectionSessionId
        ? { type: "session", sessionId: selectionSessionId }
        : selectionType === "none"
          ? { type: "none" }
          : { type: "all" };

    if (!activeProjectId) {
      queueMicrotask(() => {
        if (!cancelled) {
          setSavedAois([]);
          setIsLoadingAois(false);
        }
      });
    } else {
      queueMicrotask(() => {
        if (!cancelled) setIsLoadingAois(true);
      });

      const query = buildScopedQueryParams(activeProjectId, effectiveSelection);
      getSavedAois(query)
        .then((data) => {
          if (!cancelled) {
            const list = Array.isArray(data)
              ? data
              : ((data as unknown as { aois?: AoiFeature[] })?.aois ?? []);
            setSavedAois(list);
          }
        })
        .catch((err) => {
          console.warn("Gagal memuat saved AOIs:", err);
          if (!cancelled) setSavedAois([]);
        })
        .finally(() => {
          if (!cancelled) setIsLoadingAois(false);
        });
    }

    const handleAoiSaved = (event: Event) => {
      const customEvent = event as CustomEvent<AoiFeature>;
      const detail = customEvent.detail;
      if (!detail) return;
      if (
        !matchesActiveEntityScope(
          detail.properties.project_id,
          detail.properties.session_id,
          activeProjectId,
          effectiveSelection,
        )
      ) {
        return;
      }

      setSavedAois((prev) => {
        const id = detail.properties.aoi_id;
        const exists = prev.some((a) => a.properties.aoi_id === id);
        if (exists) {
          return prev.map((a) => (a.properties.aoi_id === id ? detail : a));
        }
        return [detail, ...prev];
      });
    };

    const handleAoiDeleted = (event: Event) => {
      const customEvent = event as CustomEvent<{ aoiId: string }>;
      if (customEvent.detail?.aoiId) {
        setSavedAois((prev) =>
          prev.filter((a) => a.properties.aoi_id !== customEvent.detail.aoiId),
        );
      }
    };

    window.addEventListener("aoi:saved", handleAoiSaved);
    window.addEventListener("aoi:deleted", handleAoiDeleted);

    return () => {
      cancelled = true;
      window.removeEventListener("aoi:saved", handleAoiSaved);
      window.removeEventListener("aoi:deleted", handleAoiDeleted);
    };
  }, [activeProjectId, selectionType, selectionSessionId]);

  return { savedAois, setSavedAois, isLoadingAois };
}
