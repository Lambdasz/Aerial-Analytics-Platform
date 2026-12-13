import React, { useState } from "react";
import * as L from "leaflet";
import "../leaflet-setup";
import type { AoiFeature } from "../types/aoi";
import type { LayerState, AnnotationFeature, SpatialGeometry } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { useManagedLayers } from "../hooks/useManagedLayers";
import { LayerCategoryFilter } from "../molecules/LayerCategoryFilter";
import { AnnotationModal } from "./dialogs/AnnotationModal";
import type { AnnotationGeomType } from "../molecules/AnnotationForm";
import { RasterLayerListSection } from "./RasterLayerListSection";
import { AnnotationListSection } from "./AnnotationListSection";
import { useI18n } from "../../../lib/i18n";

export interface LayerManagerProps {
  map?: L.Map | null;
  activeProjectId?: string | null;
  /** Layer sesi foto aktif dinamis (hanya sesi berfoto; 0 ghost layer). */
  sessionLayers?: ReadonlyArray<LayerState>;
  /** Layer AOI per sesi / project-level dinamis (0 ghost layer). */
  aoiLayers?: ReadonlyArray<LayerState>;
  /** Layer Anotasi per sesi / project-level dinamis (0 ghost layer). */
  annotationLayers?: ReadonlyArray<LayerState>;
  /** Marker terkelompok per session_id — sumber daftar per-foto di dalam tiap kartu sesi. */
  markersBySession?: ReadonlyMap<string, ReadonlyArray<DroneImageMetadata>>;
  /** image_id yang sedang disembunyikan dari peta. */
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
  /** AOI terkelompok per `layer_id` — sumber sub-daftar per-AOI di dalam kartu layer AOI. */
  aoisByLayerId?: ReadonlyMap<string, ReadonlyArray<AoiFeature>>;
  hiddenAoiIds?: ReadonlySet<string>;
  onToggleAoiHidden?: (aoiId: string) => void;
  /** Anotasi aktif ter-scope dari Single Source of Truth (`MapExplorer`). */
  annotations: AnnotationFeature[];
  annotationsByLayerId?: ReadonlyMap<string, ReadonlyArray<AnnotationFeature>>;
  hiddenAnnotationIds?: ReadonlySet<string>;
  onToggleAnnotationHidden?: (annotationId: string) => void;
  createScopeLabel?: string | null;
  onAddAnnotation: (args: {
    text: string;
    geometry: SpatialGeometry;
  }) => Promise<AnnotationFeature>;
  onEditAnnotation: (annotation: AnnotationFeature) => Promise<AnnotationFeature>;
  onRemoveAnnotation: (id: string) => Promise<boolean>;
  onLayersChange?: (layers: LayerState[]) => void;
}

export const LayerManager: React.FC<LayerManagerProps> = ({
  map,
  activeProjectId = null,
  sessionLayers,
  aoiLayers,
  annotationLayers,
  markersBySession,
  hiddenPhotoIds,
  onTogglePhotoHidden,
  aoisByLayerId,
  hiddenAoiIds,
  onToggleAoiHidden,
  annotations,
  annotationsByLayerId,
  hiddenAnnotationIds,
  onToggleAnnotationHidden,
  createScopeLabel,
  onAddAnnotation,
  onEditAnnotation,
  onRemoveAnnotation,
  onLayersChange,
}) => {
  const { t } = useI18n();
  const [isAnnotationModalOpen, setIsAnnotationModalOpen] = useState(false);
  const [editingAnnotation, setEditingAnnotation] = useState<AnnotationFeature | null>(null);
  const [isPickingAnnotation, setIsPickingAnnotation] = useState(false);
  const [pickingGeomType, setPickingGeomType] = useState<AnnotationGeomType>("Point");

  // Hook manajemen layer peta (menggabungkan layer sesi foto, AOI per sesi, Anotasi per sesi, Ortho, & Spatial Results)
  const {
    categories,
    selectedCategory,
    setSelectedCategory,
    visibleLayers,
    handleToggleVisibility,
    handleSetOpacity,
    handleReorder,
  } = useManagedLayers({
    activeProjectId,
    sessionLayers,
    aoiLayers,
    annotationLayers,
    onLayersChange,
  });

  const handleFocusAnnotation = (annotation: AnnotationFeature) => {
    if (!map) return;
    const { geometry } = annotation;

    if (geometry.type === "Point") {
      const [lng, lat] = geometry.coordinates;
      map.flyTo([lat, lng], 18, { duration: 1.2 });
    } else if (geometry.type === "LineString") {
      const positions: [number, number][] = geometry.coordinates.map(([lng, lat]) => [lat, lng]);
      const bounds = L.latLngBounds(positions);
      map.fitBounds(bounds, { padding: [40, 40], maxZoom: 18, animate: true, duration: 1.2 });
    } else if (geometry.type === "Polygon") {
      const ring = (geometry.coordinates[0] || []) as [number, number][];
      const positions: [number, number][] = ring.map(([lng, lat]) => [lat, lng]);
      const bounds = L.latLngBounds(positions);
      map.fitBounds(bounds, { padding: [40, 40], maxZoom: 18, animate: true, duration: 1.2 });
    }
  };

  const handleStartEditAnnotation = (annotation: AnnotationFeature) => {
    setEditingAnnotation(annotation);
    setIsAnnotationModalOpen(true);
    if (map) {
      handleFocusAnnotation(annotation);
    }
  };

  const handleSaveAnnotation = async (args: { text: string; geometry: SpatialGeometry }) => {
    await onAddAnnotation(args);
  };

  const handleUpdateAnnotation = async (args: { text: string; geometry: SpatialGeometry }) => {
    if (!editingAnnotation) return;
    const targetId = editingAnnotation.id || editingAnnotation.annotation_id || "";
    await onEditAnnotation({
      ...editingAnnotation,
      id: targetId,
      annotation_id: targetId,
      text: args.text,
      geometry: args.geometry,
    });
    setEditingAnnotation(null);
  };

  const handleDeleteAnnotation = async (id: string) => {
    if (!id) return;
    if (
      editingAnnotation &&
      (editingAnnotation.id === id || editingAnnotation.annotation_id === id)
    ) {
      setIsAnnotationModalOpen(false);
      setEditingAnnotation(null);
    }
    await onRemoveAnnotation(id);
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      {/* Header Info */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          paddingBottom: "8px",
          borderBottom: "1px solid rgba(16, 22, 26, 0.08)",
          marginBottom: "12px",
        }}
      >
        <span style={{ fontSize: "14px", fontWeight: 700, color: "#0f172a" }}>
          {t("m03.layer.listTitle")}
        </span>
        <span style={{ fontSize: "11px", color: "#64748b", fontWeight: 500 }}>
          {t("m03.layer.count", { count: visibleLayers.length })}
        </span>
      </div>

      {/* Category Filter Pills */}
      <LayerCategoryFilter
        categories={categories}
        selectedCategory={selectedCategory}
        onSelectCategory={setSelectedCategory}
      />

      {/* Unified Layer List & Per-Session Sublists (Photos, AOIs, Annotations) */}
      <RasterLayerListSection
        visibleLayers={visibleLayers}
        onToggleVisibility={handleToggleVisibility}
        onOpacityChange={handleSetOpacity}
        onReorder={handleReorder}
        markersBySession={markersBySession}
        hiddenPhotoIds={hiddenPhotoIds}
        onTogglePhotoHidden={onTogglePhotoHidden}
        aoisByLayerId={aoisByLayerId}
        hiddenAoiIds={hiddenAoiIds}
        onToggleAoiHidden={onToggleAoiHidden}
        annotationsByLayerId={annotationsByLayerId}
        hiddenAnnotationIds={hiddenAnnotationIds}
        onToggleAnnotationHidden={onToggleAnnotationHidden}
      />

      {/* Spatial Annotations Section */}
      <AnnotationListSection
        annotations={annotations}
        createScopeLabel={createScopeLabel}
        isPickingAnnotation={isPickingAnnotation}
        pickingGeomType={pickingGeomType}
        isAnnotationModalOpen={isAnnotationModalOpen}
        editingAnnotation={editingAnnotation}
        hasMap={Boolean(map)}
        onOpenCreateModal={() => {
          setEditingAnnotation(null);
          setIsAnnotationModalOpen(true);
        }}
        onFocusAnnotation={handleFocusAnnotation}
        onStartEditAnnotation={handleStartEditAnnotation}
        onDeleteAnnotation={(id) => {
          void handleDeleteAnnotation(id);
        }}
      />

      {/* Modal Dialog Pembuatan & Edit Anotasi Spasial */}
      <AnnotationModal
        isOpen={isAnnotationModalOpen}
        onClose={() => {
          setIsAnnotationModalOpen(false);
          setEditingAnnotation(null);
        }}
        map={map || null}
        initialAnnotation={editingAnnotation}
        onSaveAnnotation={async (data) => {
          if (editingAnnotation) {
            await handleUpdateAnnotation(data);
          } else {
            await handleSaveAnnotation(data);
          }
        }}
        onDrawingStateChange={(isPicking, geomType) => {
          setIsPickingAnnotation(isPicking);
          setPickingGeomType(geomType);
        }}
      />
    </div>
  );
};
