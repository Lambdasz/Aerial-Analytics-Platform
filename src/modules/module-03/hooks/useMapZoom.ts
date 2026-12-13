import { useState, useEffect } from "react";
import { useMap } from "react-leaflet";

/**
 * Custom hook to read and react to Leaflet map zoom level changes in real time.
 * Listens to Leaflet's "zoom" and "zoomend" events.
 */
export function useMapZoom(): number {
  const map = useMap();
  const [zoom, setZoom] = useState(() => map.getZoom());

  useEffect(() => {
    const handleZoom = () => {
      setZoom(map.getZoom());
    };

    map.on("zoom", handleZoom);
    map.on("zoomend", handleZoom);

    return () => {
      map.off("zoom", handleZoom);
      map.off("zoomend", handleZoom);
    };
  }, [map]);

  return zoom;
}
