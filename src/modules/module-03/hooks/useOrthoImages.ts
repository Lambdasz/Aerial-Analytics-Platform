import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listOrthoImages } from "../services/api";
import type { StoredImageMetadata } from "../types/storage";

/**
 * Single source of truth for saved orthomosaic metadata in Module 03.
 * Keeps `SavedOrthoImageLayer` and `SavedAoiLayer` synchronized without duplicate IPC calls.
 */
export function useOrthoImages(): ReadonlyArray<StoredImageMetadata> {
  const [orthoImages, setOrthoImages] = useState<StoredImageMetadata[]>([]);

  useEffect(() => {
    if (!isTauri()) return;
    let cancelled = false;

    const load = () => {
      listOrthoImages()
        .then((data) => {
          if (!cancelled) {
            setOrthoImages(data ?? []);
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
  }, []);

  return orthoImages;
}
