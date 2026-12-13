import React, { Component, useState, useCallback, useEffect, useMemo, type ReactNode } from "react";
import type * as L from "leaflet";
import Leaflet from "leaflet";

// Leaflet & Geoman styles
import "leaflet/dist/leaflet.css";
import "@geoman-io/leaflet-geoman-free/dist/leaflet-geoman.css";

// Module styles
import "./styles/MapCanvas.css";
import "./styles/MapLegend.css";
import "./styles/MapViewControlBar.css";
import "./styles/ImageGallerySidebar.css";
import "./styles/ImagePopupCard.css";

// State and layout
import { ImageSyncProvider } from "./store/ImageSyncContext";
import { MapExplorerLayout } from "./templates/MapExplorerLayout";

// Organisms, molecules, atoms
import { MapLeftPanel } from "./organisms/MapLeftPanel";
import { MapCanvas } from "./organisms/MapCanvas";
import { AoiContextMenu } from "./organisms/AoiContextMenu";
import { MapLegend } from "./molecules/MapLegend";
import { MapTypeThumbnail } from "./atoms/MapTypeThumbnail";
import { PluginExecutionModal } from "../../component_plugin_manager/PluginExecutionModal";

// Types and config
import type { BasemapKey } from "./config/mapConfig";
import type { LayerPayload } from "./types/map";
import type { LayerState, AnnotationFeature } from "./types/layer";
import type { StoredImageMetadata } from "./types/storage";
import { getStorageRootPath, getInstanceStatus } from "./services/api";
import { setCachedStorageRoot } from "./lib/fieldResolution";
import { useSessionImageMarkers } from "./hooks/useSessionImageMarkers";
import { useOrthoImages } from "./hooks/useOrthoImages";
import { useSavedAois } from "./hooks/useSavedAois";
import { useAnnotations } from "./hooks/useAnnotations";
import { useAoiPluginWorkflow } from "./hooks/useAoiPluginWorkflow";
import { buildSessionLayerStates, computeEffectiveHiddenPhotoIds } from "./lib/sessionLayers";
import {
  buildAnnotationSessionLayerStates,
  buildAoiSessionLayerStates,
  groupAnnotationsByLayerId,
  groupAoisByLayerId,
  resolveScopeForNewFeature,
} from "./lib/sessionOverlays";
import { isTauri } from "@tauri-apps/api/core";

// Leaflet default icon fix for Vite bundler
import markerIcon2x from "leaflet/dist/images/marker-icon-2x.png";
import markerIcon from "leaflet/dist/images/marker-icon.png";
import markerShadow from "leaflet/dist/images/marker-shadow.png";
import { translate, useI18n } from "../../lib/i18n";

delete (Leaflet.Icon.Default.prototype as { _getIconUrl?: unknown })._getIconUrl;
Leaflet.Icon.Default.mergeOptions({
  iconUrl: markerIcon,
  iconRetinaUrl: markerIcon2x,
  shadowUrl: markerShadow,
});

interface ExplorerBoundaryState {
  error: Error | null;
}

/** Keeps a render failure inside the module instead of blanking the window. */
class ExplorerErrorBoundary extends Component<{ children: ReactNode }, ExplorerBoundaryState> {
  override state: ExplorerBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ExplorerBoundaryState {
    return { error };
  }

  override render() {
    if (this.state.error) {
      return (
        <div
          role="alert"
          style={{
            padding: 24,
            margin: 24,
            borderRadius: 14,
            border: "1px solid var(--color-hairline-silver, #d6d6d6)",
            background: "var(--color-gallery-white, #fff)",
            color: "var(--color-ink, #1d1d1f)",
            fontFamily: "var(--font-sf-pro-text, sans-serif)",
          }}
        >
          <strong>{translate("m03.crash.title")}</strong>
          <p style={{ margin: "8px 0", fontSize: 13, color: "var(--color-slate, #707070)" }}>
            {this.state.error.message}
          </p>
          <button type="button" onClick={() => this.setState({ error: null })}>
            {translate("common.retry")}
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

export interface MapExplorerProps {
  /** Optional CSS class name for the outer container. */
  className?: string;
  /**
   * Inline CSS style overrides for the outer container.
   * Shallow-merged with the defaults:
   * `{ width: "100%", height: "100%", position: "relative", ...style }`
   */
  style?: React.CSSProperties;
  /** Optional callback when the layer list changes. */
  onLayersChange?: (layers: LayerState[]) => void;
  /** Optional callback when the annotation list changes. */
  onAnnotationsChange?: (annotations: AnnotationFeature[]) => void;
}

/**
 * Self-contained Composition Root for Module 03 (Aerial Image Map Explorer).
 *
 * Encapsulates:
 * - `ImageSyncProvider` for two-way synchronization between photos and the map
 * - Leaflet default icon URL fix for Vite
 * - Self-contained imports for Leaflet, Geoman, and module stylesheets
 * - State orchestration between `MapLeftPanel`, `MapCanvas`, `MapTypeThumbnail`, and `MapLegend`
 */
export const MapExplorer: React.FC<MapExplorerProps> = ({
  className,
  style,
  onLayersChange,
  onAnnotationsChange,
}) => {
  const { t } = useI18n();
  const [activeBasemap, setActiveBasemap] = useState<BasemapKey>("osm");
  const [activeLayers, setActiveLayers] = useState<LayerPayload[]>([]);
  const [layers, setLayers] = useState<LayerState[]>([]);
  const [mapInstance, setMapInstance] = useState<L.Map | null>(null);
  const [isSidebarCollapsed, setIsSidebarCollapsed] = useState<boolean>(false);
  const [isReadOnly, setIsReadOnly] = useState<boolean>(false);
  const [resolutionWarning, setResolutionWarning] = useState<string | null>(null);
  // Session photo markers & active sessions: unified via get_project_photo_sessions + get_photos.
  const {
    markers,
    markersBySession,
    sessions,
    archivedSessionCount,
    defaultSessionId,
    selection,
    setSelection,
    isLoading: isLoadingSessions,
    activeProjectId,
    scopeKey,
  } = useSessionImageMarkers();
  // Target scope when creating a new AOI or Annotation follows the active session selection.
  const createScope = useMemo(
    () => resolveScopeForNewFeature(activeProjectId, selection, defaultSessionId, sessions),
    [activeProjectId, selection, defaultSessionId, sessions],
  );
  const createScopeLabel = useMemo(() => {
    if (!createScope.projectId) return null;
    if (!createScope.sessionId) return t("m03.scope.projectLevel");
    const sessionName =
      sessions.find((s) => s.session_id === createScope.sessionId)?.name ?? createScope.sessionId;
    return t("m03.scope.targetSession", { session: sessionName });
  }, [createScope.projectId, createScope.sessionId, sessions, t]);
  // Single Source of Truth: AOIs & Annotations scoped per project and per active session.
  const { savedAois, isLoadingAois } = useSavedAois({ activeProjectId, selection });
  const { annotations, addAnnotation, editAnnotation, removeAnnotation } = useAnnotations({
    activeProjectId,
    selection,
    createScope,
  });
  useEffect(() => {
    onAnnotationsChange?.(annotations);
  }, [annotations, onAnnotationsChange]);
  // Saved orthomosaics scoped to the active project.
  const orthoImages = useOrthoImages(activeProjectId);
  // Dynamic per-session LayerState entries (only populated sessions; zero ghost layers).
  // Saved visibility/opacity overrides from SQLite are merged inside `useManagedLayers`.
  const sessionLayers = useMemo(
    () => buildSessionLayerStates(sessions, markersBySession, {}, {}, defaultSessionId),
    [sessions, markersBySession, defaultSessionId],
  );
  const aoisByLayerId = useMemo(() => groupAoisByLayerId(savedAois), [savedAois]);
  const annotationsByLayerId = useMemo(() => groupAnnotationsByLayerId(annotations), [annotations]);
  const aoiLayers = useMemo(
    () =>
      buildAoiSessionLayerStates(
        savedAois,
        sessions,
        activeProjectId,
        (sessionName) => t("m03.aoi.sessionLayerName", { session: sessionName }),
        t("m03.aoi.title"),
      ),
    [savedAois, sessions, activeProjectId, t],
  );
  const annotationLayers = useMemo(
    () =>
      buildAnnotationSessionLayerStates(
        annotations,
        sessions,
        activeProjectId,
        (sessionName) => t("m03.ann.sessionLayerName", { session: sessionName }),
        t("m03.ann.title"),
      ),
    [annotations, sessions, activeProjectId, t],
  );
  // Per-item visibility toggles from the Layers panel (reset when project/session changes).
  const [hiddenPhotoIds, setHiddenPhotoIds] = useState<ReadonlySet<string>>(() => new Set());
  const [hiddenAoiIds, setHiddenAoiIds] = useState<ReadonlySet<string>>(() => new Set());
  const [hiddenAnnotationIds, setHiddenAnnotationIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [prevScopeKey, setPrevScopeKey] = useState(scopeKey);
  if (prevScopeKey !== scopeKey) {
    setPrevScopeKey(scopeKey);
    setHiddenPhotoIds(new Set());
    setHiddenAoiIds(new Set());
    setHiddenAnnotationIds(new Set());
  }

  // Combine per-photo hidden IDs + photos from sessions whose layer card is toggled OFF.
  const effectiveHiddenPhotoIds = useMemo(
    () => computeEffectiveHiddenPhotoIds(markers, layers, hiddenPhotoIds),
    [markers, layers, hiddenPhotoIds],
  );

  const {
    contextMenuRequest,
    isPreparingClip,
    executionSession,
    handleOpenContextMenu,
    handleDismissContextMenu,
    handleAnalyzeAoiFromCard,
    handleSelectPlugin,
    handleExecutionClose,
    handleExecutionSuccess,
    handleFocusAoi,
    handleOpenAoiTab,
  } = useAoiPluginWorkflow({
    map: mapInstance,
    activeProjectId,
    markers,
    hiddenPhotoIds: effectiveHiddenPhotoIds,
    orthoImages,
  });

  const handleTogglePhotoHidden = useCallback((imageId: string) => {
    setHiddenPhotoIds((prev) => {
      const next = new Set(prev);
      if (next.has(imageId)) {
        next.delete(imageId);
      } else {
        next.add(imageId);
      }
      return next;
    });
  }, []);

  const handleToggleAoiHidden = useCallback((aoiId: string) => {
    setHiddenAoiIds((prev) => {
      const next = new Set(prev);
      if (next.has(aoiId)) {
        next.delete(aoiId);
      } else {
        next.add(aoiId);
      }
      return next;
    });
  }, []);

  const handleToggleAnnotationHidden = useCallback((annotationId: string) => {
    setHiddenAnnotationIds((prev) => {
      const next = new Set(prev);
      if (next.has(annotationId)) {
        next.delete(annotationId);
      } else {
        next.add(annotationId);
      }
      return next;
    });
  }, []);

  useEffect(() => {
    const handleImageSaved = (e: Event) => {
      const customEvent = e as CustomEvent<StoredImageMetadata>;
      const meta = customEvent.detail;
      if (meta?.display_dimensions) {
        const [w, h] = meta.display_dimensions;
        if (Math.max(w, h) < 2048) {
          setResolutionWarning(
            translate("m03.explorer.resolutionLimited", { name: meta.filename, w, h }),
          );
        }
      }
    };

    window.addEventListener("ortho_image:saved", handleImageSaved);
    return () => {
      window.removeEventListener("ortho_image:saved", handleImageSaved);
    };
  }, []);

  useEffect(() => {
    if (isTauri()) {
      void getStorageRootPath()
        .then((path) => {
          setCachedStorageRoot(path);
        })
        .catch((err) => {
          console.warn("Gagal mengambil storage root path:", err);
        });

      void getInstanceStatus()
        .then((status) => {
          setIsReadOnly(status.is_read_only);
        })
        .catch((err) => {
          console.warn("Gagal mengambil status instance:", err);
        });
    }
  }, []);

  const toggleBasemap = () => {
    setActiveBasemap((current) => (current === "osm" ? "satellite" : "osm"));
  };

  const handleLayersChange = useCallback(
    (newLayers: LayerState[]) => {
      setLayers(newLayers);
      onLayersChange?.(newLayers);
    },
    [onLayersChange],
  );

  const mergedStyle: React.CSSProperties = {
    width: "100%",
    height: "100%",
    position: "relative",
    ...style,
  };

  return (
    <ImageSyncProvider>
      {isReadOnly && (
        <div
          role="alert"
          style={{
            position: "absolute",
            top: 12,
            left: "50%",
            transform: "translateX(-50%)",
            zIndex: 2000,
            backgroundColor: "#fff3cd",
            color: "#856404",
            border: "1px solid #ffeeba",
            borderRadius: 6,
            padding: "8px 16px",
            boxShadow: "0 4px 12px rgba(0,0,0,0.15)",
            fontSize: 13,
            fontWeight: 500,
            display: "flex",
            alignItems: "center",
            gap: 8,
            pointerEvents: "auto",
          }}
        >
          <span>
            ⚠️ <strong>{t("m03.explorer.readOnlyTitle")}</strong> {t("m03.explorer.readOnlyBody")}
          </span>
        </div>
      )}
      {resolutionWarning && (
        <div
          role="alert"
          style={{
            position: "absolute",
            top: isReadOnly ? 56 : 12,
            left: "50%",
            transform: "translateX(-50%)",
            zIndex: 2000,
            backgroundColor: "#fffbe6",
            color: "#d48806",
            border: "1px solid #ffe58f",
            borderRadius: 6,
            padding: "8px 16px",
            boxShadow: "0 4px 12px rgba(0,0,0,0.15)",
            fontSize: 13,
            fontWeight: 500,
            display: "flex",
            alignItems: "center",
            gap: 10,
            pointerEvents: "auto",
            maxWidth: "85%",
          }}
        >
          <span>⚠️ {resolutionWarning}</span>
          <button
            type="button"
            onClick={() => setResolutionWarning(null)}
            style={{
              background: "none",
              border: "none",
              cursor: "pointer",
              fontSize: 16,
              color: "#8c8c8c",
              padding: 0,
              lineHeight: 1,
            }}
            title={t("m03.explorer.closeWarning")}
          >
            ×
          </button>
        </div>
      )}
      <ExplorerErrorBoundary>
        <MapExplorerLayout
          className={className}
          style={mergedStyle}
          sidebar={
            <MapLeftPanel
              map={mapInstance}
              activeProjectId={activeProjectId}
              sessions={sessions}
              archivedSessionCount={archivedSessionCount}
              defaultSessionId={defaultSessionId}
              selection={selection}
              onChangeSelection={setSelection}
              isLoadingSessions={isLoadingSessions}
              sessionLayers={sessionLayers}
              aoiLayers={aoiLayers}
              annotationLayers={annotationLayers}
              markers={markers}
              markersBySession={markersBySession}
              hiddenPhotoIds={hiddenPhotoIds}
              onTogglePhotoHidden={handleTogglePhotoHidden}
              savedAois={savedAois}
              isLoadingAois={isLoadingAois}
              aoisByLayerId={aoisByLayerId}
              hiddenAoiIds={hiddenAoiIds}
              onToggleAoiHidden={handleToggleAoiHidden}
              annotations={annotations}
              annotationsByLayerId={annotationsByLayerId}
              hiddenAnnotationIds={hiddenAnnotationIds}
              onToggleAnnotationHidden={handleToggleAnnotationHidden}
              createScope={createScope}
              createScopeLabel={createScopeLabel}
              onAddAnnotation={addAnnotation}
              onEditAnnotation={editAnnotation}
              onRemoveAnnotation={removeAnnotation}
              onLayersChange={handleLayersChange}
              onAnalyzeAoi={handleAnalyzeAoiFromCard}
              isCollapsed={isSidebarCollapsed}
              setIsCollapsed={setIsSidebarCollapsed}
            />
          }
          thumbnail={
            <MapTypeThumbnail
              activeBasemap={activeBasemap}
              onToggle={toggleBasemap}
              isSidebarCollapsed={isSidebarCollapsed}
            />
          }
          legend={<MapLegend layers={activeLayers} />}
          map={
            <MapCanvas
              activeBasemap={activeBasemap}
              activeProjectId={activeProjectId}
              layers={layers}
              aois={savedAois}
              hiddenAoiIds={hiddenAoiIds}
              annotations={annotations}
              hiddenAnnotationIds={hiddenAnnotationIds}
              markers={markers}
              orthoImages={orthoImages}
              markerScopeKey={scopeKey}
              hiddenPhotoIds={hiddenPhotoIds}
              effectiveHiddenPhotoIds={effectiveHiddenPhotoIds}
              onMapReady={setMapInstance}
              onActiveLayersChange={setActiveLayers}
              onAoiContextMenu={handleOpenContextMenu}
              onDismissAoiContextMenu={handleDismissContextMenu}
            />
          }
        />

        {isPreparingClip && (
          <div
            role="status"
            style={{
              position: "fixed",
              bottom: 24,
              left: "50%",
              transform: "translateX(-50%)",
              zIndex: 2600,
              background: "#0f172a",
              color: "#ffffff",
              padding: "10px 18px",
              borderRadius: 999,
              fontSize: 12.5,
              fontWeight: 600,
              boxShadow: "0 8px 24px rgba(15, 23, 42, 0.25)",
            }}
          >
            {t("m03.explorer.preparingClip")}
          </div>
        )}

        <AoiContextMenu
          request={contextMenuRequest}
          onClose={handleDismissContextMenu}
          onSelectPlugin={(aoi, imagery, plugin) => {
            void handleSelectPlugin(aoi, imagery, plugin);
          }}
          onFocusAoi={handleFocusAoi}
          onOpenAoiTab={handleOpenAoiTab}
        />

        {executionSession && (
          <PluginExecutionModal
            isOpen={true}
            pluginId={executionSession.plugin.id}
            target={executionSession.target}
            onClose={handleExecutionClose}
            onSuccess={(result) => {
              void handleExecutionSuccess(result);
            }}
          />
        )}
      </ExplorerErrorBoundary>
    </ImageSyncProvider>
  );
};
