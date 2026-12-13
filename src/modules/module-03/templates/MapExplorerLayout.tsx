import React from "react";

export interface MapExplorerLayoutProps {
  /** Slot for the left panel (sidebar tabs: Layers, AOI, Gallery) */
  sidebar: React.ReactNode;
  /** Slot for the basemap switcher thumbnail button (bottom left) */
  thumbnail: React.ReactNode;
  /** Slot for the spatial results legend (bottom right) */
  legend: React.ReactNode;
  /** Slot for the Leaflet map engine canvas (MapContainer & controls) */
  map: React.ReactNode;
  /** Optional CSS class name for the wrapper container */
  className?: string;
  /** Optional inline styles */
  style?: React.CSSProperties;
}

/**
 * Map Explorer layout template.
 *
 * Purely manages flex and absolute layout positioning:
 * - Left panel floats above the map (zIndex: 500)
 * - Map area fills 100% width and height
 * - Thumbnail and legend widgets are positioned over the map
 */
export const MapExplorerLayout: React.FC<MapExplorerLayoutProps> = ({
  sidebar,
  thumbnail,
  legend,
  map,
  className,
  style,
}) => {
  return (
    <div
      className={className ? `map-wrapper ${className}` : "map-wrapper"}
      style={{ position: "relative", width: "100%", height: "100%", overflow: "hidden", ...style }}
    >
      {/* =========================
          LEFT SIDEBAR SLOT
          ========================= */}
      <div
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          height: "100%",
          zIndex: 500,
          pointerEvents: "none",
        }}
      >
        {sidebar}
      </div>

      {/* =========================
          MAP & FLOATING CONTROLS SLOT
          ========================= */}
      <div style={{ width: "100%", height: "100%", position: "absolute", top: 0, left: 0 }}>
        {thumbnail}
        {legend}
        {map}
      </div>
    </div>
  );
};
