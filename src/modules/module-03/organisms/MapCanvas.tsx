import React, { useCallback, useState } from "react";
import { MapContainer, TileLayer, ScaleControl } from "react-leaflet";
import type * as L from "leaflet";
import { DEFAULT_MAP_VIEW, BASEMAPS, type BasemapKey } from "../config/mapConfig";

import { MapViewControlBar } from "./MapViewControlBar";
import { SpatialResultLayer } from "./SpatialResultLayer";
import { SavedAoiLayer, type AoiContextMenuRequest } from "./SavedAoiLayer";
import { SavedOrthoImageLayer } from "./SavedOrthoImageLayer";
import { FlightPhotoLayer } from "./FlightPhotoLayer";
import { AnnotationLayer } from "./AnnotationLayer";
import { AutoCenterOnImages } from "./AutoCenterOnImages";
import { SpatialMeasurementLayer } from "./SpatialMeasurementLayer";
import { PopupLocaleRefresher } from "./PopupLocaleRefresher";
import type { LayerPayload, MeasurementMode } from "../types/map";
import type { AoiFeature } from "../types/aoi";
import type { LayerState, AnnotationFeature } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";

export interface MapCanvasProps {
  /** Active basemap currently in use */
  activeBasemap?: BasemapKey;
  /** Active project ID from Module 1 (isolates spatial result rendering per project) */
  activeProjectId?: string | null;
  /** Active layer list from the Layer Manager */
  layers?: LayerState[];
  /** Scoped active AOI list from the Single Source of Truth */
  aois?: ReadonlyArray<AoiFeature>;
  /** Individual AOIs hidden from the Layers panel */
  hiddenAoiIds?: ReadonlySet<string>;
  /** Scoped spatial annotation feature list */
  annotations?: AnnotationFeature[];
  /** Individual annotations hidden from the Layers panel */
  hiddenAnnotationIds?: ReadonlySet<string>;
  /** Drone photo markers from the latest session (session imagery) */
  markers?: ReadonlyArray<DroneImageMetadata>;
  /** Saved orthomosaic images list (shared with SavedOrthoImageLayer & SavedAoiLayer) */
  orthoImages?: ReadonlyArray<StoredImageMetadata>;
  /** Active project/session key so AutoCenterOnImages re-centers when the project changes */
  markerScopeKey?: string | null;
  /** image_ids hidden per-photo from the Layers panel */
  hiddenPhotoIds?: ReadonlySet<string>;
  /** Combined hiddenPhotoIds + photos from sessions whose layer card is OFF (for AOI matching) */
  effectiveHiddenPhotoIds?: ReadonlySet<string>;
  /** Ref callback when the Leaflet map instance is ready */
  onMapReady?: (map: L.Map | null) => void;
  /** Callback when the spatial result layer list is updated */
  onActiveLayersChange?: (layers: LayerPayload[]) => void;
  /** Callback when the user right-clicks an AOI polygon */
  onAoiContextMenu?: (request: AoiContextMenuRequest) => void;
  /** Callback to dismiss the AOI context menu */
  onDismissAoiContextMenu?: () => void;
}

/**
 * Leaflet map engine organism (MapContainer, TileLayer, ScaleControl, and sub-layers).
 */
export const MapCanvas: React.FC<MapCanvasProps> = ({
  activeBasemap = "osm",
  activeProjectId = null,
  layers = [],
  aois = [],
  hiddenAoiIds,
  annotations = [],
  hiddenAnnotationIds,
  markers = [],
  orthoImages = [],
  markerScopeKey,
  hiddenPhotoIds,
  effectiveHiddenPhotoIds,
  onMapReady,
  onActiveLayersChange,
  onAoiContextMenu,
  onDismissAoiContextMenu,
}) => {
  const [measureMode, setMeasureMode] = useState<MeasurementMode>("off");

  const handleToggleMeasure = useCallback(() => {
    setMeasureMode((prev) => (prev === "off" ? "distance" : "off"));
  }, []);

  return (
    <MapContainer
      center={DEFAULT_MAP_VIEW.center}
      zoom={DEFAULT_MAP_VIEW.zoom}
      minZoom={3}
      maxZoom={21}
      className="leaflet-map-container"
      style={{ flex: 1, width: "100%", height: "100%" }}
      zoomControl={false}
      ref={onMapReady}
    >
      {/* =========================
          BASEMAP (TILE LAYER - TILE PANE Z-INDEX 200)
          ========================= */}
      <TileLayer
        key={activeBasemap}
        url={BASEMAPS[activeBasemap].url}
        attribution={BASEMAPS[activeBasemap].attribution}
        maxZoom={22}
        maxNativeZoom={BASEMAPS[activeBasemap].maxNativeZoom}
      />

      {/* =========================
          ORTHOMOSAIC IMAGE OVERLAYS (ORTHO PANE Z-INDEX 250)
          ========================= */}
      <SavedOrthoImageLayer layers={layers} orthoImages={orthoImages} />

      {/* =========================
          FLIGHT PHOTOS (DRAWN ABOVE ORTHO, BELOW ANALYTIC RESULTS)
          Replaces point markers: each frame drapes over the map. Vector
          analysis layers must stay clickable, so they render afterwards.
          ========================= */}
      <FlightPhotoLayer markers={markers} layers={layers} hiddenPhotoIds={hiddenPhotoIds} />

      {/* =========================
          AREA OF INTEREST (UNIFIED MULTI-PANE PER SESSION 240–440)
          ========================= */}
      <SavedAoiLayer
        aois={aois}
        hiddenAoiIds={hiddenAoiIds}
        layers={layers}
        markers={markers}
        hiddenPhotoIds={effectiveHiddenPhotoIds ?? hiddenPhotoIds}
        orthoImages={orthoImages}
        isInteractionBlocked={measureMode !== "off"}
        onAoiContextMenu={onAoiContextMenu}
        onDismissContextMenu={onDismissAoiContextMenu}
      />

      {/* =========================
          SPATIAL RESULTS (UNIFIED LAYER PANE 240–440, SCOPED PER PROJECT)
          ========================= */}
      <SpatialResultLayer
        activeProjectId={activeProjectId}
        layers={layers}
        onLayersChange={onActiveLayersChange}
      />

      {/* =========================
          SPATIAL ANNOTATIONS (UNIFIED MULTI-PANE PER SESSION 240–440)
          ========================= */}
      <AnnotationLayer
        annotations={annotations}
        hiddenAnnotationIds={hiddenAnnotationIds}
        layers={layers}
      />

      {/* =========================
          AUTO-CENTER (ONCE PER PROJECT/SESSION SCOPE)
          ========================= */}
      <AutoCenterOnImages markers={markers} resetKey={markerScopeKey} />

      {/* =========================
          SPATIAL MEASUREMENT OVERLAY (TEMPORARY RULER)
          ========================= */}
      <SpatialMeasurementLayer mode={measureMode} onModeChange={setMeasureMode} />

      {/* =========================
          MAP CONTROLS
          ========================= */}
      <MapViewControlBar
        isMeasuring={measureMode !== "off"}
        onToggleMeasure={handleToggleMeasure}
      />

      <ScaleControl position="bottomright" imperial={false} />
      <PopupLocaleRefresher />
    </MapContainer>
  );
};
