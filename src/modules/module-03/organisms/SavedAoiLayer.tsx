import React, { useEffect, useMemo, useRef, useState } from "react";
import { useMap } from "react-leaflet";
import * as L from "leaflet";
import { buildAoiPopupHtml } from "../lib/popupHtml";
import { estimatePolygonArea, isPointInPolygon } from "../lib/geoJson";
import { findImageryForAoi, type AoiMatchedImagery } from "../lib/aoiImageryMatcher";
import { ensureLayerPane } from "../lib/layerOrder";
import { aoiLayerIdForFeature, groupAoisByLayerId } from "../lib/sessionOverlays";
import { useMapZoom } from "../hooks/useMapZoom";
import { MIN_POLYGON_FEATURE_ZOOM } from "../config/mapConfig";
import type { AoiFeature } from "../types/aoi";
import type { LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";

export interface AoiContextMenuRequest {
  aoi: AoiFeature;
  matchedImagery: AoiMatchedImagery[];
  clientX: number;
  clientY: number;
  latlng: [number, number];
}

export interface SavedAoiLayerProps {
  /** Daftar AOI aktif ter-scope dari Single Source of Truth (`MapExplorer`). */
  aois?: ReadonlyArray<AoiFeature>;
  /** AOI individual yang disembunyikan dari sub-daftar panel Layers. */
  hiddenAoiIds?: ReadonlySet<string>;
  minZoom?: number;
  /** Daftar layer aktif dari Layer Manager (mengatur z-index pane, ON/OFF, dan opacity per grup AOI). */
  layers?: LayerState[];
  /** Foto sesi aktif dari MapExplorer untuk pencocokan spasial saat klik kanan AOI. */
  markers?: ReadonlyArray<DroneImageMetadata>;
  /** Foto sesi yang sedang disembunyikan per-item di panel Layers. */
  hiddenPhotoIds?: ReadonlySet<string>;
  /** Daftar citra orthomosaic aktif di MapExplorer. */
  orthoImages?: ReadonlyArray<StoredImageMetadata>;
  /** True saat alat ukur spasial aktif agar klik kanan tidak bentrok. */
  isInteractionBlocked?: boolean;
  /** Callback saat pengguna klik kanan pada poligon AOI. */
  onAoiContextMenu?: (request: AoiContextMenuRequest) => void;
  /** Callback untuk menutup context menu saat peta digeser/zoom/diklik. */
  onDismissContextMenu?: () => void;
}

const BASE_FILL_OPACITY = 0.16;
const HOVER_FILL_OPACITY = 0.28;
const DEFAULT_AOI_Z_INDEX = 350;
const EMPTY_AOIS: ReadonlyArray<AoiFeature> = [];

const getAoiArea = (aoi: AoiFeature): number => {
  if (aoi.properties.calculated_area_sq_m && aoi.properties.calculated_area_sq_m > 0) {
    return aoi.properties.calculated_area_sq_m;
  }
  return estimatePolygonArea(aoi.geometry.coordinates);
};

/**
 * Komponen Leaflet untuk merender Area of Interest (AOI) per sesi (`aoi_session:<sid>`)
 * maupun project-level (`aoi_polygons`) pada unified pane independen masing-masing,
 * sehingga urutan tampilan, opacity, ON/OFF, dan klik kiri/kanan sepenuhnya mengikuti
 * urutan drag-and-drop di Layer List.
 */
export const SavedAoiLayer: React.FC<SavedAoiLayerProps> = ({
  aois = EMPTY_AOIS,
  hiddenAoiIds,
  minZoom = MIN_POLYGON_FEATURE_ZOOM,
  layers = [],
  markers = [],
  hiddenPhotoIds,
  orthoImages = [],
  isInteractionBlocked = false,
  onAoiContextMenu,
  onDismissContextMenu,
}) => {
  const map = useMap();
  const currentZoom = useMapZoom();
  const [editingAoiId, setEditingAoiId] = useState<string | null>(null);

  const layerStateById = useMemo(
    () => new Map(layers.map((layer) => [layer.layer_id, layer])),
    [layers],
  );

  const groupedAois = useMemo(() => groupAoisByLayerId(aois), [aois]);

  const layerGroupsRef = useRef<Map<string, L.LayerGroup>>(new Map());
  const layerStateByIdRef = useRef(layerStateById);
  const aoisRef = useRef(aois);
  const hiddenAoiIdsRef = useRef(hiddenAoiIds);
  const editingAoiIdRef = useRef(editingAoiId);
  const markersRef = useRef(markers);
  const hiddenPhotoIdsRef = useRef(hiddenPhotoIds);
  const orthoImagesRef = useRef(orthoImages);
  const isInteractionBlockedRef = useRef(isInteractionBlocked);
  const onAoiContextMenuRef = useRef(onAoiContextMenu);
  const onDismissContextMenuRef = useRef(onDismissContextMenu);

  useEffect(() => {
    layerStateByIdRef.current = layerStateById;
    aoisRef.current = aois;
    hiddenAoiIdsRef.current = hiddenAoiIds;
    editingAoiIdRef.current = editingAoiId;
    markersRef.current = markers;
    hiddenPhotoIdsRef.current = hiddenPhotoIds;
    orthoImagesRef.current = orthoImages;
    isInteractionBlockedRef.current = isInteractionBlocked;
    onAoiContextMenuRef.current = onAoiContextMenu;
    onDismissContextMenuRef.current = onDismissContextMenu;
  });

  // Dengarkan event Geoman edit untuk menyembunyikan sementara AOI yang sedang di-reshape
  useEffect(() => {
    const handleEditingStarted = (event: Event) => {
      const customEvent = event as CustomEvent<{ aoiId?: string }>;
      if (customEvent.detail?.aoiId) {
        setEditingAoiId(customEvent.detail.aoiId);
      }
    };
    const handleEditingStopped = () => {
      setEditingAoiId(null);
    };

    window.addEventListener("aoi:editing-started", handleEditingStarted);
    window.addEventListener("aoi:editing-stopped", handleEditingStopped);
    return () => {
      window.removeEventListener("aoi:editing-started", handleEditingStarted);
      window.removeEventListener("aoi:editing-stopped", handleEditingStopped);
    };
  }, []);

  // Registrasi event map-level (contextmenu & dismiss) satu kali per instance `map`
  useEffect(() => {
    const isContextMenuBlocked = (originalEvent: MouseEvent): boolean => {
      if (isInteractionBlockedRef.current || editingAoiIdRef.current !== null) {
        return true;
      }
      const container = map.getContainer();
      if (
        container.classList.contains("map-drawing-passthrough") ||
        container.classList.contains("map-measuring-passthrough")
      ) {
        return true;
      }
      const target = originalEvent.target as HTMLElement | null;
      return Boolean(target?.closest(".leaflet-popup, .aoi-context-menu"));
    };

    const triggerContextMenuForAoi = (aoi: AoiFeature, e: L.LeafletMouseEvent) => {
      if (!onAoiContextMenuRef.current) return;
      if (isContextMenuBlocked(e.originalEvent)) return;

      L.DomEvent.preventDefault(e.originalEvent);
      L.DomEvent.stopPropagation(e.originalEvent);
      map.closePopup();

      const matchedImagery = findImageryForAoi(
        aoi,
        markersRef.current,
        hiddenPhotoIdsRef.current,
        orthoImagesRef.current,
      );
      onAoiContextMenuRef.current({
        aoi,
        matchedImagery,
        clientX: e.originalEvent.clientX,
        clientY: e.originalEvent.clientY,
        latlng: [e.latlng.lat, e.latlng.lng],
      });
    };

    const handleMapContextMenu = (e: L.LeafletMouseEvent) => {
      if (!onAoiContextMenuRef.current) return;
      if (isContextMenuBlocked(e.originalEvent)) return;
      if (map.getZoom() < minZoom) {
        onDismissContextMenuRef.current?.();
        return;
      }

      const clickPoint: [number, number] = [e.latlng.lng, e.latlng.lat];
      const matchedAoi = [...aoisRef.current]
        .filter((aoi) => {
          const id = aoi.properties.aoi_id;
          if (editingAoiIdRef.current && id === editingAoiIdRef.current) return false;
          if (hiddenAoiIdsRef.current?.has(id)) return false;
          const groupState = layerStateByIdRef.current.get(aoiLayerIdForFeature(aoi));
          return groupState ? groupState.is_visible : true;
        })
        .sort((a, b) => {
          const zA =
            layerStateByIdRef.current.get(aoiLayerIdForFeature(a))?.z_index ?? DEFAULT_AOI_Z_INDEX;
          const zB =
            layerStateByIdRef.current.get(aoiLayerIdForFeature(b))?.z_index ?? DEFAULT_AOI_Z_INDEX;
          return zB - zA || getAoiArea(a) - getAoiArea(b);
        })
        .find((aoi) => isPointInPolygon(clickPoint, aoi.geometry.coordinates));

      if (matchedAoi) {
        triggerContextMenuForAoi(matchedAoi, e);
        return;
      }

      onDismissContextMenuRef.current?.();
    };

    const handleDismissContext = () => {
      onDismissContextMenuRef.current?.();
    };

    map.on("click", handleDismissContext);
    map.on("contextmenu", handleMapContextMenu);
    map.on("movestart", handleDismissContext);
    map.on("zoomstart", handleDismissContext);

    return () => {
      map.off("click", handleDismissContext);
      map.off("contextmenu", handleMapContextMenu);
      map.off("movestart", handleDismissContext);
      map.off("zoomstart", handleDismissContext);
    };
  }, [map, minZoom]);

  // Render & sinkronkan setiap grup AOI (`aoi_session:<sid>` / `aoi_polygons`) pada pane miliknya
  useEffect(() => {
    const groupsMap = layerGroupsRef.current;

    // Bersihkan grup layer yang sudah tidak memiliki AOI
    Array.from(groupsMap.entries())
      .filter(([groupId]) => !groupedAois.has(groupId))
      .forEach(([groupId, group]) => {
        if (map.hasLayer(group)) {
          map.removeLayer(group);
        }
        groupsMap.delete(groupId);
      });

    const zoomVisible = currentZoom >= minZoom;

    Array.from(groupedAois.entries()).forEach(([groupId, groupAois]) => {
      const layerState = layerStateById.get(groupId);
      const isLayerVisible = layerState ? layerState.is_visible : true;
      const layerOpacity = layerState ? layerState.opacity : 1.0;
      const layerZIndex = layerState ? layerState.z_index : DEFAULT_AOI_Z_INDEX;
      const paneName = ensureLayerPane(map, groupId, layerZIndex);

      const group = groupsMap.get(groupId) ?? L.layerGroup();
      groupsMap.set(groupId, group);
      group.clearLayers();

      const shouldShowGroup = zoomVisible && isLayerVisible;
      if (!shouldShowGroup) {
        if (map.hasLayer(group)) {
          map.removeLayer(group);
        }
        return;
      }

      if (!map.hasLayer(group)) {
        group.addTo(map);
      }

      [...groupAois]
        .filter((aoi) => {
          const id = aoi.properties.aoi_id;
          if (editingAoiId && id === editingAoiId) return false;
          if (hiddenAoiIds?.has(id)) return false;
          return true;
        })
        .sort((a, b) => getAoiArea(b) - getAoiArea(a))
        .forEach((aoi) => {
          const rings = aoi.geometry.coordinates.map((ring) =>
            ring.map(([lng, lat]) => [lat, lng] as [number, number]),
          );

          const polygon = L.polygon(rings, {
            pane: paneName,
            interactive: true,
            color: "#007aff",
            opacity: layerOpacity,
            weight: 3.5,
            dashArray: "6, 6",
            fillColor: "#007aff",
            fillOpacity: BASE_FILL_OPACITY * layerOpacity,
            className: "aoi-polygon-path",
          });

          polygon.on("mouseover", () => {
            const currentOp = layerStateByIdRef.current.get(groupId)?.opacity ?? layerOpacity;
            polygon.setStyle({
              weight: 4.5,
              opacity: currentOp,
              fillOpacity: HOVER_FILL_OPACITY * currentOp,
              dashArray: "",
            });
          });

          polygon.on("mouseout", () => {
            const currentOp = layerStateByIdRef.current.get(groupId)?.opacity ?? layerOpacity;
            polygon.setStyle({
              weight: 3.5,
              opacity: currentOp,
              fillOpacity: BASE_FILL_OPACITY * currentOp,
              dashArray: "6, 6",
            });
          });

          polygon.on("click", (ev: L.LeafletMouseEvent) => {
            L.DomEvent.stopPropagation(ev.originalEvent);
          });

          polygon.bindPopup(() => buildAoiPopupHtml(aoi), {
            pane: "popupPane",
            maxWidth: 320,
            className: "aoi-custom-popup",
          });

          polygon.on("contextmenu", (ev: L.LeafletMouseEvent) => {
            if (!onAoiContextMenuRef.current) return;
            if (isInteractionBlockedRef.current || editingAoiIdRef.current !== null) return;
            const container = map.getContainer();
            if (
              container.classList.contains("map-drawing-passthrough") ||
              container.classList.contains("map-measuring-passthrough")
            ) {
              return;
            }
            const target = ev.originalEvent.target as HTMLElement | null;
            if (target?.closest(".leaflet-popup, .aoi-context-menu")) return;

            L.DomEvent.preventDefault(ev.originalEvent);
            L.DomEvent.stopPropagation(ev.originalEvent);
            map.closePopup();

            const matchedImagery = findImageryForAoi(
              aoi,
              markersRef.current,
              hiddenPhotoIdsRef.current,
              orthoImagesRef.current,
            );
            onAoiContextMenuRef.current({
              aoi,
              matchedImagery,
              clientX: ev.originalEvent.clientX,
              clientY: ev.originalEvent.clientY,
              latlng: [ev.latlng.lat, ev.latlng.lng],
            });
          });

          polygon.addTo(group);
        });
    });
  }, [map, groupedAois, layerStateById, currentZoom, minZoom, editingAoiId, hiddenAoiIds]);

  // Cleanup seluruh layerGroup saat unmount
  useEffect(() => {
    const groupsMap = layerGroupsRef.current;
    return () => {
      groupsMap.forEach((group) => {
        if (map.hasLayer(group)) {
          map.removeLayer(group);
        }
      });
      groupsMap.clear();
    };
  }, [map]);

  return null;
};
