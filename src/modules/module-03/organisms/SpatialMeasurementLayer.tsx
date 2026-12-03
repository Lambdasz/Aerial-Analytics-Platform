import React, { useEffect, useRef } from "react";
import { CircleMarker, Pane, Polygon, Polyline, useMap } from "react-leaflet";
import * as L from "leaflet";
import { toRectangleCorners, useSpatialMeasurement } from "../hooks/useSpatialMeasurement";
import type { LatLngPoint, MeasurementMode } from "../types/map";
import { MeasurementResultCard } from "../molecules/MeasurementResultCard";
import "../styles/SpatialMeasurement.css";

export interface SpatialMeasurementLayerProps {
  mode: MeasurementMode;
  onModeChange: (mode: MeasurementMode) => void;
}

const SOLID_LINE_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 3,
};

const PREVIEW_LINE_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 2,
  dashArray: "6 6",
  opacity: 0.75,
};

const POLYGON_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 2.5,
  fillColor: "#007aff",
  fillOpacity: 0.18,
};

const PREVIEW_POLYGON_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 2,
  dashArray: "6 6",
  fillColor: "#007aff",
  fillOpacity: 0.1,
};

const VERTEX_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 2.5,
  fillColor: "#ffffff",
  fillOpacity: 1,
};

const HOVER_VERTEX_STYLE: L.PathOptions = {
  color: "#007aff",
  weight: 2,
  fillColor: "#007aff",
  fillOpacity: 0.35,
};

const toLeafletLatLngs = (pts: ReadonlyArray<LatLngPoint>): [number, number][] =>
  pts.map(([lat, lng]) => [lat, lng]);

/**
 * Organism orkestrator pengukuran spasial bergaya AOI/Geoman di atas peta Leaflet:
 * mendukung garis/poligon/kotak dengan titik simpul jelas dan preview rubber-band
 * yang mengikuti gerakan kursor mouse secara real-time.
 */
export const SpatialMeasurementLayer: React.FC<SpatialMeasurementLayerProps> = ({
  mode,
  onModeChange,
}) => {
  const map = useMap();
  const panelRef = useRef<HTMLDivElement>(null);

  const handleClose = () => onModeChange("off");

  const {
    points,
    hoverPoint,
    isLocked,
    metrics,
    isCalculating,
    error,
    undoLastPoint,
    clearPoints,
    toggleLock,
  } = useSpatialMeasurement(map, mode, handleClose);

  // Lindungi interaksi tombol panel agar tidak menembus menjadi klik titik di peta Leaflet
  useEffect(() => {
    const el = panelRef.current;
    if (!el) return;
    L.DomEvent.disableClickPropagation(el);
    L.DomEvent.disableScrollPropagation(el);
  }, [mode]);

  if (mode === "off") return null;

  const activeHover = !isLocked ? hoverPoint : null;

  // Geometri final & preview rubber-band berdasarkan mode
  const rectCommitted =
    mode === "rectangle" && points.length >= 2 ? toRectangleCorners(points[0], points[1]) : [];
  const rectPreview =
    mode === "rectangle" && points.length === 1 && activeHover
      ? toRectangleCorners(points[0], activeHover)
      : [];

  const committedVertices = mode === "rectangle" ? rectCommitted : points;
  const previewVertices = mode === "rectangle" ? rectPreview : activeHover ? [activeHover] : [];

  const distancePreviewSegment =
    mode === "distance" && points.length >= 1 && activeHover
      ? [points[points.length - 1], activeHover]
      : [];

  const polygonPreviewRing =
    mode === "area" && points.length >= 2 && activeHover ? [...points, activeHover] : [];

  const polygonPreviewSegment =
    mode === "area" && points.length === 1 && activeHover ? [points[0], activeHover] : [];

  return (
    <>
      <Pane name="measurementPane" style={{ zIndex: 450 }}>
        {/* 1. Mode Jarak: garis solid + garis rubber-band mengikuti mouse */}
        {mode === "distance" && points.length >= 2 && (
          <Polyline
            positions={toLeafletLatLngs(points)}
            pathOptions={SOLID_LINE_STYLE}
            interactive={false}
          />
        )}
        {distancePreviewSegment.length === 2 && (
          <Polyline
            positions={toLeafletLatLngs(distancePreviewSegment)}
            pathOptions={PREVIEW_LINE_STYLE}
            interactive={false}
          />
        )}

        {/* 2. Mode Poligon: area solid + preview poligon/garis rubber-band mengikuti mouse */}
        {mode === "area" && points.length >= 3 && (
          <Polygon
            positions={toLeafletLatLngs(points)}
            pathOptions={POLYGON_STYLE}
            interactive={false}
          />
        )}
        {mode === "area" && points.length === 2 && (
          <Polyline
            positions={toLeafletLatLngs(points)}
            pathOptions={SOLID_LINE_STYLE}
            interactive={false}
          />
        )}
        {polygonPreviewSegment.length === 2 && (
          <Polyline
            positions={toLeafletLatLngs(polygonPreviewSegment)}
            pathOptions={PREVIEW_LINE_STYLE}
            interactive={false}
          />
        )}
        {polygonPreviewRing.length >= 3 && (
          <Polygon
            positions={toLeafletLatLngs(polygonPreviewRing)}
            pathOptions={PREVIEW_POLYGON_STYLE}
            interactive={false}
          />
        )}

        {/* 3. Mode Kotak: kotak final atau preview kotak dinamis mengikuti mouse */}
        {rectCommitted.length === 4 && (
          <Polygon
            positions={toLeafletLatLngs(rectCommitted)}
            pathOptions={POLYGON_STYLE}
            interactive={false}
          />
        )}
        {rectPreview.length === 4 && (
          <Polygon
            positions={toLeafletLatLngs(rectPreview)}
            pathOptions={PREVIEW_POLYGON_STYLE}
            interactive={false}
          />
        )}

        {/* 4. Titik-titik simpul tersimpan (putih berborder biru gaya AOI) */}
        {committedVertices.map((pos, index) => (
          <CircleMarker
            key={`measure-vertex-${index}-${pos[0]}-${pos[1]}`}
            center={[pos[0], pos[1]]}
            radius={5.5}
            pathOptions={VERTEX_STYLE}
            interactive={false}
          />
        ))}

        {/* 5. Titik preview yang ikut bergerak mengikuti mouse */}
        {previewVertices.map((pos, index) => (
          <CircleMarker
            key={`measure-hover-${index}`}
            center={[pos[0], pos[1]]}
            radius={5}
            pathOptions={HOVER_VERTEX_STYLE}
            interactive={false}
          />
        ))}
      </Pane>

      <div ref={panelRef} className="spatial-measure-container">
        <MeasurementResultCard
          mode={mode}
          pointCount={points.length}
          isLocked={isLocked}
          metrics={metrics}
          isCalculating={isCalculating}
          error={error}
          onSelectMode={(next) => onModeChange(next)}
          onToggleLock={toggleLock}
          onUndo={undoLastPoint}
          onClear={clearPoints}
          onClose={handleClose}
        />
      </div>
    </>
  );
};
