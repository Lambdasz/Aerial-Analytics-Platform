import React, { useEffect, useRef } from "react";
import { useMap } from "react-leaflet";
import * as L from "leaflet";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import { getSavedSpatialResults } from "../services/api";
import type { MapLayerCommand, LayerPayload } from "../types/map";
import type { LayerState } from "../types/layer";
import {
  buildLayerGroupWithPoints,
  resolveFeatureArea,
  resolveMultiPolygonArea,
} from "../lib/leaflet/spatialLayerBuilder";
import { ensureLayerPane, LAYER_PANE_Z_MAX } from "../lib/layerOrder";
import { filterSpatialResultsForProject, matchesActiveProject } from "../lib/spResultScope";
import { MIN_POLYGON_FEATURE_ZOOM, MIN_POINT_FEATURE_ZOOM } from "../config/mapConfig";

interface SpatialLayerEntry {
  group: L.LayerGroup;
  polygonGroup: L.LayerGroup;
  pointGroup: L.LayerGroup;
  pointLayers: L.Layer[];
}

/**
 * Adjusts opacity and fillOpacity proportionally on a Leaflet layer.
 */
function applyOpacityToLayer(layer: L.Layer, opacity: number): void {
  if ("setStyle" in layer && typeof (layer as L.Path).setStyle === "function") {
    const path = layer as L.Path;
    const target = path as unknown as {
      _baseFillOpacity?: number;
      options?: { fillOpacity?: number };
    };

    if (target._baseFillOpacity === undefined) {
      target._baseFillOpacity = target.options?.fillOpacity ?? 0.35;
    }

    if (layer instanceof L.Polygon) {
      path.setStyle({
        opacity,
        fillOpacity: opacity * target._baseFillOpacity,
      });
    } else if (layer instanceof L.CircleMarker) {
      path.setStyle({
        opacity,
        fillOpacity: opacity * target._baseFillOpacity,
      });
    } else if (layer instanceof L.Polyline) {
      path.setStyle({
        opacity,
      });
    } else {
      path.setStyle({
        opacity,
        fillOpacity: opacity * target._baseFillOpacity,
      });
    }
  } else if (
    "setOpacity" in layer &&
    typeof (layer as L.Marker | L.ImageOverlay).setOpacity === "function"
  ) {
    (layer as L.Marker | L.ImageOverlay).setOpacity(opacity);
  } else if ("eachLayer" in layer && typeof (layer as L.LayerGroup).eachLayer === "function") {
    (layer as L.LayerGroup).eachLayer((child) => applyOpacityToLayer(child, opacity));
  }
}

/**
 * Loads spatial result data from the Rust backend (from `/storage/spatial_results/` or fallback data)
 * and renders each layer onto the Leaflet map.
 *
 * Supports geometry-based Level of Detail (LOD) filtering:
 * - Polygon, square, and land-cover area features appear at zoom >= MIN_POLYGON_FEATURE_ZOOM (level 15).
 * - Spatial point features (Point/dot/tree markers) appear at zoom >= MIN_POINT_FEATURE_ZOOM (level 17).
 *
 * Supported layers within project scope:
 * - Tree detection results (Module 7)
 * - Vegetation detection results (Module 4)
 * - Land-cover classification results (Module 8)
 *
 * A layer with the same `layer_id` is replaced if the command is invoked again.
 */
export function useSpatialResultLayers(
  minPolygonZoom = MIN_POLYGON_FEATURE_ZOOM,
  minPointZoom = MIN_POINT_FEATURE_ZOOM,
  layers: LayerState[] = [],
  activeProjectId: string | null = null,
) {
  const map = useMap();
  const layersRef = useRef<Map<string, SpatialLayerEntry>>(new Map());
  const [activeLayers, setActiveLayers] = React.useState<LayerPayload[]>([]);
  const layersPropRef = useRef<LayerState[]>(layers);

  useEffect(() => {
    layersPropRef.current = layers;
  }, [layers]);

  /** Unified Leaflet pane for any spatial result layer (raster or vector), stacked by Layer List order. */
  const layerPaneFor = React.useCallback(
    (layerId: string): string => {
      const match = layersPropRef.current.find(
        (l) => l.layer_id === layerId || l.source_id === layerId,
      );
      return ensureLayerPane(map, match?.layer_id ?? layerId, match?.z_index ?? LAYER_PANE_Z_MAX);
    },
    [map],
  );

  // Preserve geometric z-order hierarchy:
  // 1. Largest polygon at the bottom, smallest polygon at the top of the screen
  // 2. Lines (LineString) above all polygons
  const enforceZOrderHierarchy = React.useCallback(() => {
    const polygonItems: { layer: L.Polygon; area: number }[] = [];
    const lineItems: L.Path[] = [];

    layersRef.current.forEach(({ polygonGroup }) => {
      if (!map.hasLayer(polygonGroup)) return;
      polygonGroup.eachLayer((subLayer) => {
        if (subLayer instanceof L.Polygon) {
          const area = (subLayer as unknown as { _calculatedArea?: number })._calculatedArea ?? 0;
          polygonItems.push({ layer: subLayer, area });
        } else if (subLayer instanceof L.Polyline) {
          lineItems.push(subLayer);
        }
      });
    });

    // Sort from LARGEST area to SMALLEST area
    polygonItems.sort((a, b) => b.area - a.area);

    // Bring to front from largest to smallest area:
    // Largest polygon is brought to front first (underneath other polygons)
    // Smallest polygon is brought to front last (rendered ON TOP on screen)
    // Lines (LineString) are always brought to front above all polygons
    const applyBringToFront = () => {
      polygonItems.forEach(({ layer }) => {
        try {
          layer.bringToFront();
        } catch {
          // Ignore if layer is not yet ready in the DOM
        }
      });
      lineItems.forEach((line) => {
        try {
          line.bringToFront();
        } catch {
          // Ignore if layer is not yet ready in the DOM
        }
      });
    };

    applyBringToFront();
    requestAnimationFrame(applyBringToFront);
  }, [map]);

  // Reactively sync changes to the `layers` prop (opacity & on/off)
  useEffect(() => {
    // 1. Apply opacity and stacking order (pane z-index) to all existing layers
    layers.forEach((layer) => {
      const entry =
        layersRef.current.get(layer.layer_id) ??
        (layer.source_id ? layersRef.current.get(layer.source_id) : undefined);
      if (entry) {
        ensureLayerPane(map, layer.layer_id, layer.z_index);
        if (layer.source_id && layer.source_id !== layer.layer_id) {
          ensureLayerPane(map, layer.source_id, layer.z_index);
        }
        applyOpacityToLayer(entry.polygonGroup, layer.opacity);
        applyOpacityToLayer(entry.pointGroup, layer.opacity);
      }
    });

    // 2. Sync visibility with the map canvas
    const currentZoom = map.getZoom();
    const showPolygons = currentZoom >= minPolygonZoom;
    const showPoints = currentZoom >= minPointZoom;

    layersRef.current.forEach(({ polygonGroup, pointGroup }, layerId) => {
      const matchingLayer = layers.find((l) => l.layer_id === layerId || l.source_id === layerId);
      const isVisible = matchingLayer !== undefined ? matchingLayer.is_visible : true;

      if (!isVisible) {
        if (map.hasLayer(polygonGroup)) {
          map.removeLayer(polygonGroup);
        }
        if (map.hasLayer(pointGroup)) {
          map.removeLayer(pointGroup);
        }
        return;
      }

      const isPolygonAttached = map.hasLayer(polygonGroup);
      if (showPolygons && !isPolygonAttached) {
        map.addLayer(polygonGroup);
      } else if (!showPolygons && isPolygonAttached) {
        map.removeLayer(polygonGroup);
      }

      const isPointAttached = map.hasLayer(pointGroup);
      if (showPoints && !isPointAttached) {
        map.addLayer(pointGroup);
      } else if (!showPoints && isPointAttached) {
        map.removeLayer(pointGroup);
      }
    });

    // Enforce z-order hierarchy: smallest polygons and lines stay on top
    enforceZOrderHierarchy();
  }, [enforceZOrderHierarchy, layers, map, minPolygonZoom, minPointZoom]);

  useEffect(() => {
    let cancelled = false;

    // Sync visibility of all spatial result layers on zoom in/out:
    // - Polygons / squares appear at zoom 15 and above
    // - Points / dots / small markers appear at zoom 17 and above
    const syncVisibility = () => {
      const currentZoom = map.getZoom();
      const showPolygons = currentZoom >= minPolygonZoom;
      const showPoints = currentZoom >= minPointZoom;

      layersRef.current.forEach(({ polygonGroup, pointGroup }, layerId) => {
        const matchingLayer = layersPropRef.current.find(
          (l) => l.layer_id === layerId || l.source_id === layerId,
        );
        const isVisible = matchingLayer !== undefined ? matchingLayer.is_visible : true;

        if (!isVisible) {
          if (map.hasLayer(polygonGroup)) {
            map.removeLayer(polygonGroup);
          }
          if (map.hasLayer(pointGroup)) {
            map.removeLayer(pointGroup);
          }
          return;
        }

        const isPolygonAttached = map.hasLayer(polygonGroup);
        if (showPolygons && !isPolygonAttached) {
          map.addLayer(polygonGroup);
        } else if (!showPolygons && isPolygonAttached) {
          map.removeLayer(polygonGroup);
        }

        const isPointAttached = map.hasLayer(pointGroup);
        if (showPoints && !isPointAttached) {
          map.addLayer(pointGroup);
        } else if (!showPoints && isPointAttached) {
          map.removeLayer(pointGroup);
        }
      });
      enforceZOrderHierarchy();
    };

    map.on("zoom", syncVisibility);
    map.on("zoomend", syncVisibility);

    const renderCommands = (commands: MapLayerCommand[]) => {
      const loadedLayers: LayerPayload[] = [];

      // Order layers so polygons are at the bottom (1), lines in the middle (2), and tree points on top (3).
      // Among polygon layers, larger-area layers are placed underneath so smaller inner areas sit on top.
      const sortedCommands = [...commands].sort((a, b) => {
        const getScore = (cmd: MapLayerCommand) => {
          if (cmd.payload.display_preference.type === "image_overlay") return 0;
          const hasPoint = cmd.payload.spatial_results.some((r) => r.geometry.type === "Point");
          if (hasPoint) return 3;
          const hasLine = cmd.payload.spatial_results.some(
            (r) => r.geometry.type === "LineString" || r.geometry.type === "MultiLineString",
          );
          if (hasLine) return 2;
          return 1; // Polygon / MultiPolygon
        };

        const scoreDiff = getScore(a) - getScore(b);
        if (scoreDiff !== 0) return scoreDiff;

        if (getScore(a) === 1) {
          const getTotalArea = (cmd: MapLayerCommand) =>
            cmd.payload.spatial_results.reduce((acc, r) => {
              if (r.geometry.type === "Polygon") {
                return acc + resolveFeatureArea(r.properties, r.geometry.coordinates);
              }
              if (r.geometry.type === "MultiPolygon") {
                return acc + resolveMultiPolygonArea(r.properties, r.geometry.coordinates);
              }
              return acc;
            }, 0);
          return getTotalArea(b) - getTotalArea(a);
        }

        return 0;
      });

      const currentZoom = map.getZoom();
      const showPolygons = currentZoom >= minPolygonZoom;
      const showPoints = currentZoom >= minPointZoom;

      sortedCommands.forEach(({ action, payload }) => {
        if (action !== "load_spatial_result") return;

        const existing = layersRef.current.get(payload.layer_id);
        if (existing) {
          if (map.hasLayer(existing.polygonGroup)) {
            map.removeLayer(existing.polygonGroup);
          }
          if (map.hasLayer(existing.pointGroup)) {
            map.removeLayer(existing.pointGroup);
          }
          if (map.hasLayer(existing.group)) {
            map.removeLayer(existing.group);
          }
        }

        const { group, polygonGroup, pointGroup, pointLayers } = buildLayerGroupWithPoints(
          payload,
          true,
          layerPaneFor(payload.layer_id),
        );

        const matching = layersPropRef.current.find(
          (l) => l.layer_id === payload.layer_id || l.source_id === payload.layer_id,
        );
        const isVisible = matching !== undefined ? matching.is_visible : true;
        const opacity = matching !== undefined ? matching.opacity : 1.0;

        if (opacity !== 1.0) {
          applyOpacityToLayer(polygonGroup, opacity);
          applyOpacityToLayer(pointGroup, opacity);
        }

        if (isVisible) {
          if (showPolygons) {
            map.addLayer(polygonGroup);
          }
          if (showPoints) {
            map.addLayer(pointGroup);
          }
        }
        layersRef.current.set(payload.layer_id, { group, polygonGroup, pointGroup, pointLayers });
        loadedLayers.push(payload);
      });
      setActiveLayers(loadedLayers);
      enforceZOrderHierarchy();
    };

    // Load project-scoped spatial result data from SQLite (`sp_result` table)
    if (activeProjectId) {
      getSavedSpatialResults(activeProjectId)
        .then((savedPayloads) => {
          if (cancelled) return;
          const rawPayloads = Array.isArray(savedPayloads)
            ? savedPayloads
            : ((savedPayloads as unknown as { results?: LayerPayload[] })?.results ?? []);
          const payloads = filterSpatialResultsForProject(rawPayloads, activeProjectId);
          if (payloads.length > 0) {
            const cmds: MapLayerCommand[] = payloads.map((payload) => ({
              action: "load_spatial_result",
              payload,
            }));
            renderCommands(cmds);
          }
        })
        .catch((err) => {
          console.warn("Gagal memuat saved spatial layers:", err);
        });
    }

    // Event listener when a new spatial result is saved (active project only)
    const handleSpatialResultSaved = (event: Event) => {
      const customEvent = event as CustomEvent<LayerPayload>;
      if (customEvent.detail) {
        const payload = customEvent.detail;
        if (!matchesActiveProject(payload.project_id, activeProjectId)) {
          return;
        }
        const existing = layersRef.current.get(payload.layer_id);
        if (existing) {
          if (map.hasLayer(existing.polygonGroup)) {
            map.removeLayer(existing.polygonGroup);
          }
          if (map.hasLayer(existing.pointGroup)) {
            map.removeLayer(existing.pointGroup);
          }
          if (map.hasLayer(existing.group)) {
            map.removeLayer(existing.group);
          }
        }

        const currentZoom = map.getZoom();
        const showPolygons = currentZoom >= minPolygonZoom;
        const showPoints = currentZoom >= minPointZoom;
        const { group, polygonGroup, pointGroup, pointLayers } = buildLayerGroupWithPoints(
          payload,
          true,
          layerPaneFor(payload.layer_id),
        );

        const matching = layersPropRef.current.find(
          (l) => l.layer_id === payload.layer_id || l.source_id === payload.layer_id,
        );
        const isVisible = matching !== undefined ? matching.is_visible : true;
        const opacity = matching !== undefined ? matching.opacity : 1.0;

        if (opacity !== 1.0) {
          applyOpacityToLayer(polygonGroup, opacity);
          applyOpacityToLayer(pointGroup, opacity);
        }

        if (isVisible) {
          if (showPolygons) {
            map.addLayer(polygonGroup);
          }
          if (showPoints) {
            map.addLayer(pointGroup);
          }
        }
        layersRef.current.set(payload.layer_id, { group, polygonGroup, pointGroup, pointLayers });
        setActiveLayers((prev) => [
          ...prev.filter((l) => l.layer_id !== payload.layer_id),
          payload,
        ]);
        enforceZOrderHierarchy();
      }
    };

    const handleSpatialResultDeleted = (event: Event) => {
      const customEvent = event as CustomEvent<{ id: string }>;
      const id = customEvent.detail?.id;
      if (!id) return;

      const existing = layersRef.current.get(id);
      if (existing) {
        if (map.hasLayer(existing.polygonGroup)) {
          map.removeLayer(existing.polygonGroup);
        }
        if (map.hasLayer(existing.pointGroup)) {
          map.removeLayer(existing.pointGroup);
        }
        if (map.hasLayer(existing.group)) {
          map.removeLayer(existing.group);
        }
        layersRef.current.delete(id);
      }
      setActiveLayers((prev) => prev.filter((l) => l.layer_id !== id));
    };

    window.addEventListener("spatial_result:saved", handleSpatialResultSaved);
    window.addEventListener("spatial_result:deleted", handleSpatialResultDeleted);

    let unlistenSaved: (() => void) | undefined;
    let unlistenDeleted: (() => void) | undefined;

    if (isTauri()) {
      void listen<LayerPayload>("spatial_result:saved", (event) => {
        handleSpatialResultSaved(
          new CustomEvent("spatial_result:saved", { detail: event.payload }),
        );
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenSaved = fn;
        }
      });

      void listen<{ id: string }>("spatial_result:deleted", (event) => {
        handleSpatialResultDeleted(
          new CustomEvent("spatial_result:deleted", { detail: event.payload }),
        );
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenDeleted = fn;
        }
      });
    }

    const currentLayers = layersRef.current;

    return () => {
      cancelled = true;
      window.removeEventListener("spatial_result:saved", handleSpatialResultSaved);
      window.removeEventListener("spatial_result:deleted", handleSpatialResultDeleted);
      unlistenSaved?.();
      unlistenDeleted?.();
      map.off("zoom", syncVisibility);
      map.off("zoomend", syncVisibility);
      currentLayers.forEach(({ polygonGroup, pointGroup, group }) => {
        if (map.hasLayer(polygonGroup)) {
          map.removeLayer(polygonGroup);
        }
        if (map.hasLayer(pointGroup)) {
          map.removeLayer(pointGroup);
        }
        if (map.hasLayer(group)) {
          map.removeLayer(group);
        }
      });
      currentLayers.clear();
      setActiveLayers([]);
    };
  }, [activeProjectId, enforceZOrderHierarchy, layerPaneFor, map, minPolygonZoom, minPointZoom]);

  // Handle clicking the Detail button inside a Leaflet mini-popup to open SpResultDetailModal
  useEffect(() => {
    const handleMiniPopupClick = (ev: MouseEvent) => {
      const target = ev.target as HTMLElement | null;
      const btn = target?.closest<HTMLButtonElement>("[data-action='open-sp-result-detail']");
      if (!btn) return;

      ev.preventDefault();
      ev.stopPropagation();

      const layerId = btn.getAttribute("data-layer-id");
      if (!layerId) return;

      const rawIdx = Number.parseInt(btn.getAttribute("data-feature-index") ?? "0", 10);
      const featureIndex = Number.isFinite(rawIdx) && rawIdx >= 0 ? rawIdx : 0;

      map.closePopup();
      window.dispatchEvent(
        new CustomEvent("open-sp-result-detail", {
          detail: { layerId, featureIndex },
        }),
      );
    };

    document.addEventListener("click", handleMiniPopupClick, true);
    return () => {
      document.removeEventListener("click", handleMiniPopupClick, true);
    };
  }, [map]);

  return { activeLayers };
}
