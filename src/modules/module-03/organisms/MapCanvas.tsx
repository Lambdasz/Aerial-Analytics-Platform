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
  /** Basemap aktif yang sedang digunakan */
  activeBasemap?: BasemapKey;
  /** ID proyek aktif dari Modul 1 (mengisolasi render hasil spasial per proyek) */
  activeProjectId?: string | null;
  /** Daftar layer aktif dari Layer Manager */
  layers?: LayerState[];
  /** Daftar AOI aktif ter-scope dari Single Source of Truth */
  aois?: ReadonlyArray<AoiFeature>;
  /** AOI individual yang disembunyikan dari panel Layers */
  hiddenAoiIds?: ReadonlySet<string>;
  /** Daftar fitur anotasi spasial ter-scope */
  annotations?: AnnotationFeature[];
  /** Anotasi individual yang disembunyikan dari panel Layers */
  hiddenAnnotationIds?: ReadonlySet<string>;
  /** Marker foto drone dari sesi terbaru (session imagery) */
  markers?: ReadonlyArray<DroneImageMetadata>;
  /** Daftar citra orthomosaic tersimpan (dibagikan ke SavedOrthoImageLayer & SavedAoiLayer) */
  orthoImages?: ReadonlyArray<StoredImageMetadata>;
  /** Kunci proyek/sesi aktif agar AutoCenterOnImages menyesuaikan saat proyek berganti */
  markerScopeKey?: string | null;
  /** image_id yang disembunyikan per-foto dari panel Layers */
  hiddenPhotoIds?: ReadonlySet<string>;
  /** Gabungan hiddenPhotoIds + foto dari sesi yang kartu layer-nya OFF (untuk AOI matching) */
  effectiveHiddenPhotoIds?: ReadonlySet<string>;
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
          AREA OF INTEREST (UNIFIED MULTI-PANE PER SESI 240–440)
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
          SPATIAL ANNOTATIONS (UNIFIED MULTI-PANE PER SESI 240–440)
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
