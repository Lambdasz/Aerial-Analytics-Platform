import { useContext, useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listOrthoImages } from "../services/api";
import { filterOrthosForProject } from "../lib/sessionLayers";
import type { StoredImageMetadata } from "../types/storage";
import { CurrentProjectContext } from "../../../shell/currentProject";
import { readSavedProjectId } from "./useSessionImageMarkers";

/**
 * Single source of truth for saved orthomosaic metadata in Module 03, scoped to
 * the currently active Module 1 project so creating or switching projects never
 * leaks orthomosaics from another project.
 */
export function useOrthoImages(
  explicitProjectId?: string | null,
): ReadonlyArray<StoredImageMetadata> {
  const projectCtx = useContext(CurrentProjectContext);
  const activeProjectId =
    explicitProjectId !== undefined
      ? explicitProjectId
      : projectCtx
        ? projectCtx.currentProjectId
        : readSavedProjectId();

  const [orthoImages, setOrthoImages] = useState<StoredImageMetadata[]>([]);

  useEffect(() => {
    if (!isTauri()) return;
    let cancelled = false;

    if (!activeProjectId) {
      queueMicrotask(() => {
        if (!cancelled) setOrthoImages([]);
      });
      return () => {
        cancelled = true;
      };
    }

    const load = () => {
      listOrthoImages(activeProjectId)
        .then((data) => {
          if (!cancelled) {
            setOrthoImages(filterOrthosForProject(data ?? [], activeProjectId));
          }
        })
        .catch((err) => {
          console.warn("[useOrthoImages] Gagal memuat daftar citra orthomosaic:", err);
        });
    };

    load();

    const handleChanged = () => {
      load();
    };

    window.addEventListener("ortho_image:saved", handleChanged);
    window.addEventListener("ortho_image:deleted", handleChanged);

    return () => {
      cancelled = true;
      window.removeEventListener("ortho_image:saved", handleChanged);
      window.removeEventListener("ortho_image:deleted", handleChanged);
    };
  }, [activeProjectId]);

  return orthoImages;
}
