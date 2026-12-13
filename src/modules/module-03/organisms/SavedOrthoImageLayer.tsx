import React, { useCallback, useEffect, useRef, useState } from "react";
import { useMap } from "react-leaflet";
import * as L from "leaflet";
import { listOrthoImages } from "../services/api";
import type { StoredImageMetadata } from "../types/storage";
import type { LayerState } from "../types/layer";
import { isValidWgs84Bounds, resolveOrthoDisplayUrl } from "../lib/leaflet/spatialLayerBuilder";
import { getCachedStorageRoot, subscribeStorageRoot } from "../lib/fieldResolution";
import { MAX_DISPLAY_FILE_SIZE_BYTES, MIN_ORTHO_ZOOM } from "../config/mapConfig";
import { buildOrthoPopupHtml } from "../lib/popupHtml";
import { showToast } from "../lib/toaster";
import { ensureLayerPane } from "../lib/layerOrder";
import { translate } from "../../../lib/i18n";

export interface SavedOrthoImageLayerProps {
  layers?: LayerState[];
  /** Orthomosaic image list already loaded at the MapExplorer level (avoids duplicate fetches). */
  orthoImages?: ReadonlyArray<StoredImageMetadata>;
}

/**
 * Organism for selectively and efficiently rendering saved orthomosaic images (JPG/PNG)
 * on the Leaflet map:
 * 1. Size constraint: display preview <= 5 MB (MAX_DISPLAY_FILE_SIZE_BYTES).
 * 2. Spatial constraint: only loads images that intersect the active map viewport.
 * 3. Altitude/zoom constraint: only displayed at zoom >= 16 (MIN_ORTHO_ZOOM). Below 16, overlays are detached.
 * 4. ON/OFF Toggle Mode:
 *    - ON (Normal): Renders the orthomosaic image bitmap.
 *    - OFF (Memory Saver): Detaches the image bitmap, only showing a blue outline border on hover.
 */
export const SavedOrthoImageLayer: React.FC<SavedOrthoImageLayerProps> = ({
  layers = [],
  orthoImages,
}) => {
  const map = useMap();
  const [internalImages, setInternalImages] = useState<StoredImageMetadata[]>([]);
  const images = orthoImages ?? internalImages;
  const layerGroupRef = useRef<L.LayerGroup | null>(null);
  const activeOverlaysRef = useRef<Map<string, L.ImageOverlay>>(new Map());
  const overlayUrlsRef = useRef<Map<string, string>>(new Map());
  const activeOutlinesRef = useRef<Map<string, L.Rectangle>>(new Map());
  const [storageRoot, setStorageRoot] = useState<string | null>(() => getCachedStorageRoot());

  // In-memory fallback state when `layers` prop is not provided (primary persistence is in SQLite via LayerManager)
  const [displayModes, setDisplayModes] = useState<Record<string, boolean>>({});

  // Load image list from storage (only when not supplied via the `orthoImages` prop)
  useEffect(() => {
    let cancelled = false;
    const isManagedExternally = orthoImages !== undefined;

    const loadImages = () => {
      if (isManagedExternally) return;
      listOrthoImages()
        .then((data) => {
          if (!cancelled) {
            setInternalImages(data || []);
          }
        })
        .catch((err) => {
          console.error("Gagal memuat citra untuk layer peta:", err);
        });
    };

    loadImages();

    // Event listener when a new image is imported or updated
    const handleImageChanged = () => {
      loadImages();
    };

    // Event listener when an image is deleted (immediately detach overlay from the map)
    const handleImageDeleted = (e: Event) => {
      const customEvent = e as CustomEvent<{ id: string }>;
      const deletedId = customEvent.detail?.id;
      if (deletedId && layerGroupRef.current) {
        const overlay = activeOverlaysRef.current.get(deletedId);
        if (overlay) {
          layerGroupRef.current.removeLayer(overlay);
          activeOverlaysRef.current.delete(deletedId);
          overlayUrlsRef.current.delete(deletedId);
        }
        const outline = activeOutlinesRef.current.get(deletedId);
        if (outline) {
          layerGroupRef.current.removeLayer(outline);
          activeOutlinesRef.current.delete(deletedId);
        }
      }
      loadImages();
    };

    window.addEventListener("ortho_image:saved", handleImageChanged);
    window.addEventListener("ortho_image:deleted", handleImageDeleted);

    const unsubscribeRoot = subscribeStorageRoot(() => {
      setStorageRoot(getCachedStorageRoot());
    });

    return () => {
      cancelled = true;
      window.removeEventListener("ortho_image:saved", handleImageChanged);
      window.removeEventListener("ortho_image:deleted", handleImageDeleted);
      unsubscribeRoot();
    };
  }, [orthoImages]);

  // Initialize custom `orthoPane` (z-index 250) so orthomosaic imagery always sits at the bottom
  // above the basemap (200), but below AOIs (350) and spatial analysis results (400)
  useEffect(() => {
    if (map && !map.getPane("orthoPane")) {
      const pane = map.createPane("orthoPane");
      pane.style.zIndex = "250";
      pane.classList.add("aap-raster-click-layer");
    }
  }, [map]);

  // Selective & lazy reconciliation logic for image overlays and outlines
  const updateOverlays = useCallback(() => {
    let group = layerGroupRef.current;
    if (!group) {
      group = L.layerGroup();
      layerGroupRef.current = group;
    }

    if (!map.hasLayer(group)) {
      map.addLayer(group);
    }

    if (!map.getPane("orthoPane")) {
      const pane = map.createPane("orthoPane");
      pane.style.zIndex = "250";
      pane.classList.add("aap-raster-click-layer");
    }

    const currentZoom = map.getZoom();
    const mapBounds = map.getBounds();
    const activeOverlays = activeOverlaysRef.current;
    const overlayUrls = overlayUrlsRef.current;
    const activeOutlines = activeOutlinesRef.current;

    // CONDITION 4: Zoom threshold >= 16. If zoom < 16, ensure overlays and outlines are detached from the DOM
    if (currentZoom < MIN_ORTHO_ZOOM) {
      if (activeOverlays.size > 0 || activeOutlines.size > 0) {
        group.clearLayers();
        activeOverlays.clear();
        overlayUrls.clear();
        activeOutlines.clear();
      }
      return;
    }

    // Set of keys for valid images within the viewport
    const visibleKeys = new Set<string>();

    images.forEach((img) => {
      if (img.is_corrupted) {
        return;
      }

      // CONDITION 0: Drone orthomosaic images only (not result_image analysis photos / non-ortho rasters)
      if (
        img.category === "raster" ||
        img.file_path?.includes("result_image") ||
        !img.bounds ||
        !isValidWgs84Bounds(img.bounds)
      ) {
        return;
      }

      const imgKey = img.id || img.filename;

      // CONDITION 2: Display preview size must not exceed 5 MB
      if (img.display_size_bytes && img.display_size_bytes > MAX_DISPLAY_FILE_SIZE_BYTES) {
        return;
      }

      // CONDITION 3: Spatial culling - if the user's viewport is far from the photo area, do not load it
      const imgBounds = L.latLngBounds(img.bounds);
      if (!mapBounds.intersects(imgBounds)) {
        return;
      }

      // Check layer visibility in LayerManager
      const matchingLayer = layers.find(
        (l) =>
          (img.id && (l.source_id === img.id || l.layer_id === img.id)) ||
          l.layer_name === img.filename,
      );

      // Full synchronization with layer: ON/OFF status is determined directly by layer visibility!
      const isEnabled = matchingLayer ? matchingLayer.is_visible : (displayModes[imgKey] ?? true);

      const opacity = matchingLayer ? matchingLayer.opacity : 1.0;
      // Each listed ortho has its own pane, stacked by its position in the layer list.
      const pane = matchingLayer
        ? ensureLayerPane(map, matchingLayer.layer_id, matchingLayer.z_index)
        : "orthoPane";
      visibleKeys.add(imgKey);

      if (isEnabled) {
        // === ON MODE: Display Ortho Image ===
        // 1. Remove outline if one previously existed
        const existingOutline = activeOutlines.get(imgKey);
        if (existingOutline) {
          group.removeLayer(existingOutline);
          activeOutlines.delete(imgKey);
        }

        // 2. Get web-ready display image URL (safe from .tif/.tiff)
        const resolvedUrl = resolveOrthoDisplayUrl(img, storageRoot);
        if (!resolvedUrl) return;

        // 3. If overlay already exists, update URL if storage root changed, plus opacity & popup content
        const existingOverlay = activeOverlays.get(imgKey);
        if (existingOverlay) {
          if (overlayUrls.get(imgKey) !== resolvedUrl) {
            existingOverlay.setUrl(resolvedUrl);
            overlayUrls.set(imgKey, resolvedUrl);
          }
          existingOverlay.setOpacity(opacity);
          existingOverlay.setPopupContent(buildOrthoPopupHtml(img, true));
          return;
        }

        try {
          const overlay = L.imageOverlay(resolvedUrl, img.bounds, {
            opacity,
            interactive: true,
            className: "ortho-image-overlay",
            pane,
          });

          overlay.bindPopup(() => buildOrthoPopupHtml(img, true), {
            maxWidth: 350,
            className: "apple-glass-popup",
          });

          overlay.addTo(group);
          activeOverlays.set(imgKey, overlay);
          overlayUrls.set(imgKey, resolvedUrl);
        } catch (err) {
          console.error("Gagal menambahkan image overlay:", err);
        }
      } else {
        // === OFF MODE: Hide Image (Memory Saver), Enable Blue Hover Outline ===
        // 1. Remove image overlay from DOM canvas to free VRAM memory
        const existingOverlay = activeOverlays.get(imgKey);
        if (existingOverlay) {
          group.removeLayer(existingOverlay);
          activeOverlays.delete(imgKey);
          overlayUrls.delete(imgKey);
        }

        // 2. If outline already exists on the map, just update its popup content
        const existingOutline = activeOutlines.get(imgKey);
        if (existingOutline) {
          existingOutline.setPopupContent(buildOrthoPopupHtml(img, false));
          return;
        }

        try {
          // Create a transparent rectangle around the bounds
          const outline = L.rectangle(img.bounds, {
            color: "#007aff",
            weight: 0,
            opacity: 0,
            fillColor: "#007aff",
            fillOpacity: 0,
            interactive: true,
            className: "ortho-outline-rect",
            pane,
          });

          // When mouse hovers over the image area: show blue outline border
          outline.on("mouseover", () => {
            outline.setStyle({
              color: "#007aff",
              weight: 2.5,
              opacity: 1,
              fillColor: "#007aff",
              fillOpacity: 0.08,
            });
          });

          // When mouse leaves the image area: hide blue outline border again
          outline.on("mouseout", () => {
            if (outline.isPopupOpen()) {
              return; // Keep the blue outline visible while the popup is open
            }
            outline.setStyle({
              weight: 0,
              opacity: 0,
              fillOpacity: 0,
            });
          });

          outline.on("popupclose", () => {
            outline.setStyle({
              weight: 0,
              opacity: 0,
              fillOpacity: 0,
            });
          });

          outline.bindPopup(() => buildOrthoPopupHtml(img, false), {
            maxWidth: 350,
            className: "apple-glass-popup",
          });

          outline.addTo(group);
          activeOutlines.set(imgKey, outline);
        } catch (err) {
          console.error("Gagal menambahkan outline rectangle:", err);
        }
      }
    });

    // Detach overlays and outlines that moved out of the viewport or no longer meet criteria
    for (const [key, overlay] of activeOverlays.entries()) {
      if (!visibleKeys.has(key)) {
        group.removeLayer(overlay);
        activeOverlays.delete(key);
        overlayUrls.delete(key);
      }
    }
    for (const [key, outline] of activeOutlines.entries()) {
      if (!visibleKeys.has(key)) {
        group.removeLayer(outline);
        activeOutlines.delete(key);
      }
    }
  }, [displayModes, images, layers, map, storageRoot]);

  // Handle ON/OFF toggle button click events inside the Leaflet Popup
  useEffect(() => {
    const handleGlobalClick = (ev: MouseEvent) => {
      const target = ev.target as HTMLElement | null;
      const btn = target?.closest<HTMLButtonElement>("[data-action='toggle-ortho']");
      if (!btn) return;

      ev.preventDefault();
      ev.stopPropagation();

      const targetId = btn.getAttribute("data-id");
      if (!targetId) return;

      // Find matching layer for this image
      const matchingLayer = layers.find(
        (l) =>
          (l.source_id && l.source_id === targetId) ||
          l.layer_id === targetId ||
          l.layer_name === targetId,
      );

      const currentVal = matchingLayer
        ? matchingLayer.is_visible
        : (displayModes[targetId] ?? true);
      const nextVal = !currentVal;

      // 1. Dispatch event to LayerManager so the sidebar ON/OFF button stays synchronized
      const layerIdToToggle = matchingLayer ? matchingLayer.layer_id : targetId;
      window.dispatchEvent(
        new CustomEvent("toggle-layer-visibility", {
          detail: { layerId: layerIdToToggle, nextState: nextVal },
        }),
      );

      // 2. Sync local fallback state for immediate render (SQLite persistence is handled by useManagedLayers)
      setDisplayModes((prev) => {
        const nextMap: Record<string, boolean> = { ...prev, [targetId]: nextVal };
        if (matchingLayer) {
          if (matchingLayer.layer_id) nextMap[matchingLayer.layer_id] = nextVal;
          if (matchingLayer.source_id) nextMap[matchingLayer.source_id] = nextVal;
          if (matchingLayer.layer_name) nextMap[matchingLayer.layer_name] = nextVal;
        }
        return nextMap;
      });

      if (!nextVal) {
        void showToast(translate("m03.ortho.memorySaver"), "warning");
      } else {
        void showToast(translate("m03.ortho.shownNormal"), "success");
      }

      map.closePopup();
    };

    // Prevent click interference on Leaflet popups
    const handlePopupOpen = (e: L.PopupEvent) => {
      const container = e.popup.getElement();
      if (container) {
        L.DomEvent.disableClickPropagation(container);
      }
    };

    map.on("popupopen", handlePopupOpen);
    document.addEventListener("click", handleGlobalClick, true);

    return () => {
      map.off("popupopen", handlePopupOpen);
      document.removeEventListener("click", handleGlobalClick, true);
    };
  }, [displayModes, layers, map]);

  // Attach map interaction event listeners (moveend & zoomend)
  useEffect(() => {
    updateOverlays();

    const handleMapMovement = () => {
      updateOverlays();
    };

    map.on("zoomend", handleMapMovement);
    map.on("moveend", handleMapMovement);

    return () => {
      map.off("zoomend", handleMapMovement);
      map.off("moveend", handleMapMovement);
    };
  }, [map, updateOverlays]);

  // Clean up group and map layers on component unmount
  useEffect(() => {
    const activeOverlays = activeOverlaysRef.current;
    const overlayUrls = overlayUrlsRef.current;
    const activeOutlines = activeOutlinesRef.current;
    return () => {
      if (layerGroupRef.current) {
        layerGroupRef.current.clearLayers();
        map.removeLayer(layerGroupRef.current);
        layerGroupRef.current = null;
      }
      activeOverlays.clear();
      overlayUrls.clear();
      activeOutlines.clear();
    };
  }, [map]);

  return null;
};
