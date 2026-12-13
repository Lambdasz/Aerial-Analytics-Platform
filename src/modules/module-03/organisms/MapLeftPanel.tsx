import React from "react";
import { ImageGallerySidebar } from "./ImageGallerySidebar";
import { LayerManager } from "./LayerManager";
import { AoiToolbar } from "./AoiToolbar";
import { SpResultListPanel } from "./SpResultListPanel";
import { PlotAnalyticsPanel } from "../../module-09/PlotAnalyticsPanel";
import { MapSearchBar } from "../molecules/MapSearchBar";
import { FlightSessionSelector } from "../molecules/FlightSessionSelector";
import L from "leaflet";

import type { AoiFeature } from "../types/aoi";
import type { LayerState, AnnotationFeature, SpatialGeometry } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { SessionPhotoSummary, SessionSelection } from "../types/session";
import type { EntityCreateScope } from "../lib/sessionOverlays";
import { useI18n } from "../../../lib/i18n";

interface MapLeftPanelProps {
  map: L.Map | null;
  activeProjectId: string | null;
  sessions: ReadonlyArray<SessionPhotoSummary>;
  archivedSessionCount: number;
  defaultSessionId: string | null;
  selection: SessionSelection;
  onChangeSelection: (next: SessionSelection) => void;
  isLoadingSessions?: boolean;
  sessionLayers: ReadonlyArray<LayerState>;
  aoiLayers: ReadonlyArray<LayerState>;
  annotationLayers: ReadonlyArray<LayerState>;
  markers: ReadonlyArray<DroneImageMetadata>;
  markersBySession: ReadonlyMap<string, ReadonlyArray<DroneImageMetadata>>;
  /** image_ids hidden per-photo (Layers panel) */
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
  savedAois: AoiFeature[];
  isLoadingAois?: boolean;
  aoisByLayerId: ReadonlyMap<string, ReadonlyArray<AoiFeature>>;
  hiddenAoiIds?: ReadonlySet<string>;
  onToggleAoiHidden?: (aoiId: string) => void;
  annotations: AnnotationFeature[];
  annotationsByLayerId: ReadonlyMap<string, ReadonlyArray<AnnotationFeature>>;
  hiddenAnnotationIds?: ReadonlySet<string>;
  onToggleAnnotationHidden?: (annotationId: string) => void;
  createScope: EntityCreateScope;
  createScopeLabel?: string | null;
  onAddAnnotation: (args: {
    text: string;
    geometry: SpatialGeometry;
  }) => Promise<AnnotationFeature>;
  onEditAnnotation: (annotation: AnnotationFeature) => Promise<AnnotationFeature>;
  onRemoveAnnotation: (id: string) => Promise<boolean>;
  onLayersChange?: (layers: LayerState[]) => void;
  onAnalyzeAoi?: (aoi: AoiFeature, anchorRect?: DOMRect) => void;
  isCollapsed: boolean;
  setIsCollapsed: (collapsed: boolean) => void;
}

export const MapLeftPanel: React.FC<MapLeftPanelProps> = ({
  map,
  activeProjectId,
  sessions,
  archivedSessionCount,
  defaultSessionId,
  selection,
  onChangeSelection,
  isLoadingSessions,
  sessionLayers,
  aoiLayers,
  annotationLayers,
  markers,
  markersBySession,
  hiddenPhotoIds,
  onTogglePhotoHidden,
  savedAois,
  isLoadingAois,
  aoisByLayerId,
  hiddenAoiIds,
  onToggleAoiHidden,
  annotations,
  annotationsByLayerId,
  hiddenAnnotationIds,
  onToggleAnnotationHidden,
  createScope,
  createScopeLabel,
  onAddAnnotation,
  onEditAnnotation,
  onRemoveAnnotation,
  onLayersChange,
  onAnalyzeAoi,
  isCollapsed,
  setIsCollapsed,
}) => {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = React.useState<string>("layers");

  React.useEffect(() => {
    const handleOpenGallery = () => {
      setActiveTab("gallery");
      setIsCollapsed(false);
    };
    const handleOpenResults = () => {
      setActiveTab("results");
      setIsCollapsed(false);
    };
    const handleOpenAoi = () => {
      setActiveTab("aoi");
      setIsCollapsed(false);
    };
    window.addEventListener("open-gallery-tab", handleOpenGallery);
    window.addEventListener("open-results-tab", handleOpenResults);
    window.addEventListener("open-aoi-tab", handleOpenAoi);
    return () => {
      window.removeEventListener("open-gallery-tab", handleOpenGallery);
      window.removeEventListener("open-results-tab", handleOpenResults);
      window.removeEventListener("open-aoi-tab", handleOpenAoi);
    };
  }, [setIsCollapsed]);

  return (
    <div
      style={{
        position: "relative",
        width: isCollapsed ? "0px" : "380px",
        height: "100%",
        display: "flex",
        flexDirection: "column",
        transition: "width 0.3s cubic-bezier(0.4, 0.0, 0.2, 1)",
        zIndex: 500,
      }}
    >
      {/* SEARCH BAR (ALWAYS VISIBLE, FLOATING OVER MAP WHEN COLLAPSED) */}
      <div
        style={{
          position: "absolute",
          top: "15px",
          left: "15px",
          width: "350px", // Remains 350px even when panel is 0px
          zIndex: 501,
          pointerEvents: "auto",
        }}
      >
        <MapSearchBar onMenuClick={() => setIsCollapsed(!isCollapsed)} />
      </div>

      {/* SIDEBAR CONTENT (TABS & CONTENT) */}
      <div
        style={{
          width: "380px",
          height: "100%",
          background: "linear-gradient(180deg, #f8fafc 0%, #ffffff 100%)",
          borderRight: "1px solid rgba(0, 0, 0, 0.06)",
          display: "flex",
          flexDirection: "column",
          paddingTop: "70px" /* Spacer for Search Bar */,
          opacity: isCollapsed ? 0 : 1,
          pointerEvents: isCollapsed ? "none" : "auto",
          transition: "opacity 0.2s",
          visibility: isCollapsed ? "hidden" : "visible",
          boxShadow: isCollapsed ? "none" : "4px 0 24px -4px rgba(0, 0, 0, 0.05)",
          overflow: "hidden",
          fontFamily: "var(--font-sf-pro-text)",
        }}
      >
        <div
          style={{
            padding: "0 15px",
            background: "transparent",
          }}
        >
          <div
            style={{
              display: "flex",
              gap: "4px",
              background: "rgba(241, 245, 249, 0.8)",
              padding: "4px",
              borderRadius: "999px",
              margin: "10px 0 14px 0",
              border: "1px solid rgba(226, 232, 240, 0.8)",
            }}
          >
            {[
              { id: "layers", label: t("m03.tab.layers") },
              { id: "aoi", label: t("m03.tab.aoi") },
              { id: "results", label: t("m03.category.spatialResult") },
              { id: "plots", label: t("m03.tab.plots") },
              { id: "gallery", label: t("m03.tab.gallery") },
            ].map((tab) => (
              <div
                key={tab.id}
                role="button"
                tabIndex={0}
                onClick={() => setActiveTab(tab.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    setActiveTab(tab.id);
                  }
                }}
                style={{
                  flex: 1,
                  textAlign: "center",
                  padding: "6px 8px",
                  borderRadius: "999px",
                  fontSize: "12px",
                  fontWeight: activeTab === tab.id ? 600 : 500,
                  color: activeTab === tab.id ? "#0f172a" : "#64748b",
                  background: activeTab === tab.id ? "#ffffff" : "transparent",
                  boxShadow:
                    activeTab === tab.id
                      ? "0 2px 8px -1px rgba(0, 0, 0, 0.08), 0 1px 2px rgba(0, 0, 0, 0.04)"
                      : "none",
                  cursor: "pointer",
                  transition: "all 0.2s cubic-bezier(0.4, 0, 0.2, 1)",
                  whiteSpace: "nowrap",
                  outline: "none",
                  userSelect: "none",
                }}
              >
                {tab.label}
              </div>
            ))}
          </div>

          <FlightSessionSelector
            activeProjectId={activeProjectId}
            sessions={sessions}
            archivedSessionCount={archivedSessionCount}
            defaultSessionId={defaultSessionId}
            selection={selection}
            onChangeSelection={onChangeSelection}
            isLoading={isLoadingSessions}
          />
        </div>

        <div
          style={{
            flex: 1,
            position: "relative",
            overflow: "hidden",
            color: "var(--color-ink)",
            background: "var(--color-studio-mist)",
          }}
        >
          <div
            className="no-scrollbar"
            style={{
              display: activeTab === "layers" ? "block" : "none",
              height: "100%",
              overflowY: "auto",
              padding: "15px",
            }}
          >
            <LayerManager
              map={map}
              activeProjectId={activeProjectId}
              sessionLayers={sessionLayers}
              aoiLayers={aoiLayers}
              annotationLayers={annotationLayers}
              markersBySession={markersBySession}
              hiddenPhotoIds={hiddenPhotoIds}
              onTogglePhotoHidden={onTogglePhotoHidden}
              aoisByLayerId={aoisByLayerId}
              hiddenAoiIds={hiddenAoiIds}
              onToggleAoiHidden={onToggleAoiHidden}
              annotations={annotations}
              annotationsByLayerId={annotationsByLayerId}
              hiddenAnnotationIds={hiddenAnnotationIds}
              onToggleAnnotationHidden={onToggleAnnotationHidden}
              createScopeLabel={createScopeLabel}
              onAddAnnotation={onAddAnnotation}
              onEditAnnotation={onEditAnnotation}
              onRemoveAnnotation={onRemoveAnnotation}
              onLayersChange={onLayersChange}
            />
          </div>
          <div
            className="no-scrollbar"
            style={{
              display: activeTab === "aoi" ? "block" : "none",
              height: "100%",
              overflowY: "auto",
              padding: "15px",
            }}
          >
            <AoiToolbar
              map={map}
              savedAois={savedAois}
              isLoadingAois={isLoadingAois}
              createScope={createScope}
              createScopeLabel={createScopeLabel}
              onAnalyzeAoi={onAnalyzeAoi}
            />
          </div>
          <div
            className="no-scrollbar"
            style={{
              display: activeTab === "results" ? "block" : "none",
              height: "100%",
              overflowY: "auto",
              padding: "15px",
            }}
          >
            <SpResultListPanel map={map} activeProjectId={activeProjectId} />
          </div>
          <div
            className="no-scrollbar"
            style={{
              display: activeTab === "plots" ? "block" : "none",
              height: "100%",
              overflowY: "auto",
              padding: "15px",
            }}
          >
            <PlotAnalyticsPanel />
          </div>
          <div
            className="no-scrollbar"
            style={{
              display: activeTab === "gallery" ? "block" : "none",
              height: "100%",
              overflowY: "auto",
              padding: "15px",
            }}
          >
            <ImageGallerySidebar map={map} markers={markers} />
          </div>
        </div>
      </div>
    </div>
  );
};
