import React, { useState } from "react";
import * as L from "leaflet";
import "../leaflet-setup";
import type { AoiFeature } from "../types/aoi";
import type { LayerState, AnnotationFeature, SpatialGeometry } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { summarizeSessionGsdWarnings } from "../lib/photoGsdNotice";
import { useManagedLayers } from "../hooks/useManagedLayers";
import { LayerCategoryFilter } from "../molecules/LayerCategoryFilter";
import { AnnotationModal } from "./dialogs/AnnotationModal";
import type { AnnotationGeomType } from "../molecules/AnnotationForm";
import { RasterLayerListSection } from "./RasterLayerListSection";
import { AnnotationListSection } from "./AnnotationListSection";
import { useI18n } from "../../../lib/i18n";

interface LayerManagerProps {
  map?: L.Map | null;
  activeProjectId?: string | null;
  /** Dynamic active photo session layers (sessions with photos only; zero ghost layers). */
  sessionLayers?: ReadonlyArray<LayerState>;
  /** Dynamic per-session / project-level AOI layers (zero ghost layers). */
  aoiLayers?: ReadonlyArray<LayerState>;
  /** Dynamic per-session / project-level Annotation layers (zero ghost layers). */
  annotationLayers?: ReadonlyArray<LayerState>;
  /** Markers grouped by session_id — source for the per-photo list inside each session card. */
  markersBySession?: ReadonlyMap<string, ReadonlyArray<DroneImageMetadata>>;
  /** image_ids currently hidden from the map. */
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
  /** AOIs grouped by `layer_id` — source for the per-AOI sublist inside each AOI layer card. */
  aoisByLayerId?: ReadonlyMap<string, ReadonlyArray<AoiFeature>>;
  hiddenAoiIds?: ReadonlySet<string>;
  onToggleAoiHidden?: (aoiId: string) => void;
  /** Scoped active annotations from the Single Source of Truth (`MapExplorer`). */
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

  // Map layer management hook (combines photo session layers, per-session AOIs, per-session Annotations, Orthos, & Spatial Results)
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

  const hasSessionLayers = (sessionLayers?.length ?? 0) > 0;
  const gsdSummary = summarizeSessionGsdWarnings(
    markersBySession ? Array.from(markersBySession.values()).flat() : [],
  );

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      {/* Header Info */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          paddingBottom: "8px",
          borderBottom: "1px solid var(--border)",
          marginBottom: "12px",
        }}
      >
        <span style={{ fontSize: "14px", fontWeight: 700, color: "var(--text)" }}>
          {t("m03.layer.listTitle")}
        </span>
        <span style={{ fontSize: "11px", color: "var(--text-muted)", fontWeight: 500 }}>
          {t("m03.layer.count", { count: visibleLayers.length })}
        </span>
      </div>

      {/* Category Filter Pills */}
      <LayerCategoryFilter
        categories={categories}
        selectedCategory={selectedCategory}
        onSelectCategory={setSelectedCategory}
      />

      {hasSessionLayers && (
        <div
          style={{
            marginBottom: "10px",
            padding: "7px 10px",
            borderRadius: "8px",
            fontSize: "11px",
            lineHeight: 1.4,
            background:
              gsdSummary.totalFlagged > 0 ? "var(--warning-tint)" : "var(--surface-muted)",
            border:
              gsdSummary.mslCount > 0
                ? "1px solid var(--warning)"
                : gsdSummary.hfovCount > 0
                  ? "1px solid var(--warning-border)"
                  : "1px solid var(--border)",
            color: gsdSummary.totalFlagged > 0 ? "var(--warning-text)" : "var(--text-body)",
          }}
        >
          <div>{t("m03.layer.photoEstimateNote")}</div>
          {gsdSummary.mslCount > 0 && (
            <div style={{ marginTop: "4px", fontWeight: 600 }}>
              {t("m03.layer.gsdWarnMslCount", { count: gsdSummary.mslCount })}
            </div>
          )}
          {gsdSummary.hfovCount > 0 && (
            <div style={{ marginTop: "4px" }}>
              {t("m03.layer.gsdWarnHfovCount", { count: gsdSummary.hfovCount })}
            </div>
          )}
        </div>
      )}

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

      {/* Create & Edit Spatial Annotation Modal Dialog */}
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
