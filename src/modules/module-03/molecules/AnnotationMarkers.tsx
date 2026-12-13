import React from "react";
import * as L from "leaflet";
import { Marker, Polyline, Polygon, Popup } from "react-leaflet";
import type { AnnotationFeature } from "../types/layer";
import { buildAnnotationPopupHtml } from "../lib/popupHtml";
import { estimatePolygonArea } from "../lib/geoJson";
import { useI18n } from "../../../lib/i18n";

export interface AnnotationMarkersProps {
  annotations: AnnotationFeature[];
  isVisible?: boolean;
  /** Leaflet pane name from the unified Layer List (`aapLayer_spatial_annotations`). */
  pane?: string;
  /** Layer opacity from the Layer Manager (0..1). */
  opacity?: number;
}

const stopLeafletClickPropagation = {
  click: (e: L.LeafletMouseEvent) => {
    L.DomEvent.stopPropagation(e.originalEvent);
  },
};

export const AnnotationMarkers: React.FC<AnnotationMarkersProps> = ({
  annotations,
  isVisible = true,
  pane,
  opacity = 1.0,
}) => {
  // Subscribes to the UI language so the popup HTML below is rebuilt when it changes.
  useI18n();
  if (!isVisible) {
    return null;
  }

  // Sort annotations: largest polygons at the bottom, smallest polygons above them, lines above polygons
  const sortedAnnotations = [...annotations].sort((a, b) => {
    const typeScore = (geom: AnnotationFeature["geometry"]) => {
      if (geom.type === "Polygon") return 1;
      if (geom.type === "LineString") return 2;
      return 3; // Point
    };
    const diff = typeScore(a.geometry) - typeScore(b.geometry);
    if (diff !== 0) return diff;

    if (a.geometry.type === "Polygon" && b.geometry.type === "Polygon") {
      const areaA = estimatePolygonArea(a.geometry.coordinates);
      const areaB = estimatePolygonArea(b.geometry.coordinates);
      return areaB - areaA;
    }
    return 0;
  });

  return (
    <>
      {sortedAnnotations.map((annotation) => {
        const { geometry } = annotation;
        const keyId = annotation.id || annotation.annotation_id;

        if (geometry.type === "Point") {
          const [longitude, latitude] = geometry.coordinates;

          return (
            <Marker
              key={keyId}
              position={[latitude, longitude]}
              pane={pane}
              opacity={opacity}
              eventHandlers={stopLeafletClickPropagation}
            >
              <Popup pane="popupPane" maxWidth={320} className="aoi-custom-popup">
                <div
                  dangerouslySetInnerHTML={{
                    __html: buildAnnotationPopupHtml(annotation),
                  }}
                />
              </Popup>
            </Marker>
          );
        }

        if (geometry.type === "LineString") {
          const positions: [number, number][] = geometry.coordinates.map(([lng, lat]) => [
            lat,
            lng,
          ]);

          return (
            <Polyline
              key={keyId}
              positions={positions}
              pane={pane}
              eventHandlers={stopLeafletClickPropagation}
              pathOptions={{
                color: "#f59e0b",
                weight: 4,
                opacity: 0.95 * opacity,
                lineCap: "round",
                lineJoin: "round",
                dashArray: "6, 8",
              }}
            >
              <Popup pane="popupPane" maxWidth={320} className="aoi-custom-popup">
                <div
                  dangerouslySetInnerHTML={{
                    __html: buildAnnotationPopupHtml(annotation),
                  }}
                />
              </Popup>
            </Polyline>
          );
        }

        if (geometry.type === "Polygon") {
          const outerRing = geometry.coordinates[0] || [];
          const positions: [number, number][] = outerRing.map(([lng, lat]) => [lat, lng]);

          return (
            <Polygon
              key={keyId}
              positions={positions}
              pane={pane}
              eventHandlers={stopLeafletClickPropagation}
              pathOptions={{
                color: "#f59e0b",
                opacity,
                fillColor: "#f59e0b",
                fillOpacity: 0.22 * opacity,
                weight: 3.5,
                dashArray: "5, 5",
                className: "annotation-polygon-path",
              }}
            >
              <Popup pane="popupPane" maxWidth={320} className="aoi-custom-popup">
                <div
                  dangerouslySetInnerHTML={{
                    __html: buildAnnotationPopupHtml(annotation),
                  }}
                />
              </Popup>
            </Polygon>
          );
        }

        return null;
      })}
    </>
  );
};
