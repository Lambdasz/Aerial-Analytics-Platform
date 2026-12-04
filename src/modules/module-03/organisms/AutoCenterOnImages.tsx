import { useEffect, useRef } from "react";
import { useMap } from "react-leaflet";
import * as L from "leaflet";
import type { DroneImageMetadata } from "../types/marker";

/**
 * Fits the map to the given session photo markers, once per non-empty scope
 * (`resetKey`, e.g. `projectId:sessionId`). Switching projects/sessions resets
 * the guard so the map automatically follows the newly selected imagery.
 * Silent no-op while markers are empty (no project / session / GPS data).
 */
export const AutoCenterOnImages: React.FC<{
  markers: ReadonlyArray<DroneImageMetadata>;
  resetKey?: string | null;
}> = ({ markers, resetKey }) => {
  const map = useMap();
  const lastCenteredKey = useRef<string | null>(null);

  useEffect(() => {
    const targetKey = resetKey ?? "__default__";
    if (markers.length === 0 || lastCenteredKey.current === targetKey) return;
    lastCenteredKey.current = targetKey;
    const points = markers.map((m) => [m.latitude, m.longitude] as [number, number]);
    map.fitBounds(L.latLngBounds(points), {
      padding: [60, 60],
      maxZoom: 17,
      animate: true,
      duration: 1.2,
    });
  }, [markers, map, resetKey]);

  return null;
};
