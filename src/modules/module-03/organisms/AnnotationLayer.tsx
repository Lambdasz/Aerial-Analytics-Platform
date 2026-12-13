import React, { useEffect, useMemo } from "react";
import { useMap } from "react-leaflet";
import { AnnotationMarkers } from "../molecules/AnnotationMarkers";
import { useMapZoom } from "../hooks/useMapZoom";
import { MIN_POINT_FEATURE_ZOOM, MIN_POLYGON_FEATURE_ZOOM } from "../config/mapConfig";
import { ensureLayerPane } from "../lib/layerOrder";
import { groupAnnotationsByLayerId } from "../lib/sessionOverlays";
import type { AnnotationFeature, LayerState } from "../types/layer";

export interface AnnotationLayerProps {
  annotations: AnnotationFeature[];
  /** Anotasi individual yang disembunyikan dari sub-daftar panel Layers. */
  hiddenAnnotationIds?: ReadonlySet<string>;
  /** Daftar layer aktif dari Layer Manager (mengatur z-index pane, ON/OFF, dan opacity per grup Anotasi). */
  layers?: LayerState[];
  minPointZoom?: number;
  minPolygonZoom?: number;
}

const DEFAULT_ANNOTATION_Z_INDEX = 420;

/**
 * Organism pembungkus AnnotationMarkers yang merender anotasi per sesi
 * (`annotation_session:<sid>`) maupun project-level (`spatial_annotations`) pada
 * unified pane masing-masing sehingga urutan tampilan, ON/OFF, opacity, dan klik
 * mengikuti urutan drag-and-drop di Layer List serta LOD zoom threshold.
 */
export const AnnotationLayer: React.FC<AnnotationLayerProps> = ({
  annotations,
  hiddenAnnotationIds,
  layers = [],
  minPointZoom = MIN_POINT_FEATURE_ZOOM,
  minPolygonZoom = MIN_POLYGON_FEATURE_ZOOM,
}) => {
  const map = useMap();
  const currentZoom = useMapZoom();

  const layerStateById = useMemo(
    () => new Map(layers.map((layer) => [layer.layer_id, layer])),
    [layers],
  );

  const groupedEntries = useMemo(() => {
    const grouped = groupAnnotationsByLayerId(annotations);
    return Array.from(grouped.entries()).map(([groupId, items]) => {
      const state = layerStateById.get(groupId);
      const isVisible = state ? state.is_visible : true;
      const opacity = state ? state.opacity : 1.0;
      const zIndex = state ? state.z_index : DEFAULT_ANNOTATION_Z_INDEX;
      const paneName = ensureLayerPane(map, groupId, zIndex);
      const visibleItems = isVisible
        ? items.filter((annotation) => {
            const id = annotation.id || annotation.annotation_id || "";
            if (id && hiddenAnnotationIds?.has(id)) return false;
            const isPoint = annotation.geometry.type === "Point";
            const threshold = isPoint ? minPointZoom : minPolygonZoom;
            return currentZoom >= threshold;
          })
        : [];
      return { groupId, paneName, opacity, zIndex, visibleItems };
    });
  }, [
    annotations,
    layerStateById,
    map,
    hiddenAnnotationIds,
    minPointZoom,
    minPolygonZoom,
    currentZoom,
  ]);

  useEffect(() => {
    groupedEntries.forEach((entry) => {
      ensureLayerPane(map, entry.groupId, entry.zIndex);
    });
  }, [map, groupedEntries]);

  return (
    <>
      {groupedEntries.map((entry) => (
        <AnnotationMarkers
          key={entry.groupId}
          annotations={entry.visibleItems}
          isVisible={entry.visibleItems.length > 0}
          pane={entry.paneName}
          opacity={entry.opacity}
        />
      ))}
    </>
  );
};
