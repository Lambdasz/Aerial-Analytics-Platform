import { useEffect, useState } from "react";

import { loadImagePreview, loadImageThumbnail } from "../../../lib/imagePreview";

/** Loads a high-res preview (revoking its blob URL on unmount) with thumbnail fallback. */
export function useAerialFrameUrl(filePath: string): { url: string | null; failed: boolean } {
  const [state, setState] = useState<{
    path: string;
    url: string | null;
    failed: boolean;
  }>({ path: "", url: null, failed: false });

  useEffect(() => {
    if (!filePath) return;
    let cancelled = false;
    let ownedObjectUrl: string | null = null;

    loadImagePreview(filePath)
      .then((previewUrl) => {
        if (cancelled) {
          URL.revokeObjectURL(previewUrl);
          return;
        }
        ownedObjectUrl = previewUrl;
        setState({ path: filePath, url: previewUrl, failed: false });
      })
      .catch(() =>
        loadImageThumbnail(filePath)
          .then((thumbUrl) => {
            if (!cancelled) {
              setState({ path: filePath, url: thumbUrl, failed: false });
            }
          })
          .catch(() => {
            if (!cancelled) {
              setState({ path: filePath, url: null, failed: true });
            }
          }),
      );

    return () => {
      cancelled = true;
      if (ownedObjectUrl) {
        URL.revokeObjectURL(ownedObjectUrl);
      }
    };
  }, [filePath]);

  if (state.path !== filePath) {
    return { url: null, failed: false };
  }
  return { url: state.url, failed: state.failed };
}
