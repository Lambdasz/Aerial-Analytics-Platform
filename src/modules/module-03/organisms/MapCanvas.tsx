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
import type { LayerState, AnnotationFeature } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";

export interface MapCanvasProps {
  /** Basemap aktif yang sedang digunakan */
  activeBasemap?: BasemapKey;
  /** Daftar layer aktif dari Layer Manager */
  layers?: LayerState[];
  /** Daftar fitur anotasi spasial titik */
  annotations?: AnnotationFeature[];
  /** Marker foto drone dari sesi terbaru (session imagery) */
  markers?: ReadonlyArray<DroneImageMetadata>;
  /** Daftar citra orthomosaic tersimpan (dibagikan ke SavedOrthoImageLayer & SavedAoiLayer) */
  orthoImages?: ReadonlyArray<StoredImageMetadata>;
  /** Kunci proyek/sesi aktif agar AutoCenterOnImages menyesuaikan saat proyek berganti */
  markerScopeKey?: string | null;
  /** image_id yang disembunyikan per-foto dari panel Layers */
  hiddenPhotoIds?: ReadonlySet<string>;
  /** Callback ref saat instance Leaflet map siap */
  onMapReady?: (map: L.Map | null) => void;
  /** Callback saat daftar layer hasil spasial diperbarui */
  onActiveLayersChange?: (layers: LayerPayload[]) => void;
  /** Callback saat pengguna klik kanan pada poligon AOI */
  onAoiContextMenu?: (request: AoiContextMenuRequest) => void;
  /** Callback untuk menutup context menu AOI */
  onDismissAoiContextMenu?: () => void;
}

/**
 * Organism mesin peta Leaflet (MapContainer, TileLayer, ScaleControl, dan sub-layer).
 */
export const MapCanvas: React.FC<MapCanvasProps> = ({
  activeBasemap = "osm",
  layers = [],
  annotations = [],
  markers = [],
  orthoImages = [],
  markerScopeKey,
  hiddenPhotoIds,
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
          AREA OF INTEREST (AOI PANE Z-INDEX 350)
          ========================= */}
      <SavedAoiLayer
        markers={markers}
        hiddenPhotoIds={hiddenPhotoIds}
        orthoImages={orthoImages}
        isInteractionBlocked={measureMode !== "off"}
        onAoiContextMenu={onAoiContextMenu}
        onDismissContextMenu={onDismissAoiContextMenu}
      />

      {/* =========================
          SPATIAL RESULTS (OVERLAY PANE Z-INDEX 400 & MARKER PANE 600)
          ========================= */}
      <SpatialResultLayer layers={layers} onLayersChange={onActiveLayersChange} />

      {/* =========================
          SPATIAL ANNOTATIONS (OVERLAY PANE Z-INDEX 400 & MARKER PANE 600)
          ========================= */}
      <AnnotationLayer annotations={annotations} />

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
