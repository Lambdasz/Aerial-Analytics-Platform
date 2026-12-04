import React, { Component, useState, useCallback, useEffect, type ReactNode } from "react";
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
import { useAoiPluginWorkflow } from "./hooks/useAoiPluginWorkflow";
import { isTauri } from "@tauri-apps/api/core";

// Leaflet default icon fix for Vite bundler
import markerIcon2x from "leaflet/dist/images/marker-icon-2x.png";
import markerIcon from "leaflet/dist/images/marker-icon.png";
import markerShadow from "leaflet/dist/images/marker-shadow.png";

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
          <strong>Map Explorer hit an error</strong>
          <p style={{ margin: "8px 0", fontSize: 13, color: "var(--color-slate, #707070)" }}>
            {this.state.error.message}
          </p>
          <button type="button" onClick={() => this.setState({ error: null })}>
            Try again
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

export interface MapExplorerProps {
  /** Nama kelas CSS opsional untuk kontainer terluar */
  className?: string;
  /**
   * Override gaya CSS inline untuk kontainer terluar.
   * Nilai ini DIGABUNG (shallow merge) dengan default:
   * `{ width: "100%", height: "100%", position: "relative", ...style }`
   */
  style?: React.CSSProperties;
  /** Callback opsional saat daftar layer mengalami perubahan */
  onLayersChange?: (layers: LayerState[]) => void;
  /** Callback opsional saat daftar anotasi mengalami perubahan */
  onAnnotationsChange?: (annotations: AnnotationFeature[]) => void;
}

/**
 * Composition Root mandiri untuk Modul 03 (Aerial Image Map Explorer).
 *
 * Mengenkapsulasi:
 * - ImageSyncProvider untuk sinkronisasi dua arah foto dan peta
 * - Perbaikan Leaflet default icon URL pada Vite
 * - Impor mandiri style Leaflet, Geoman, dan stylesheet modul
 * - Orkestrasi state antara MapLeftPanel, MapCanvas, MapTypeThumbnail, dan MapLegend
 */
export const MapExplorer: React.FC<MapExplorerProps> = ({
  className,
  style,
  onLayersChange,
  onAnnotationsChange,
}) => {
  const [activeBasemap, setActiveBasemap] = useState<BasemapKey>("osm");
  const [activeLayers, setActiveLayers] = useState<LayerPayload[]>([]);
  const [layers, setLayers] = useState<LayerState[]>([]);
  const [annotations, setAnnotations] = useState<AnnotationFeature[]>([]);
  const [mapInstance, setMapInstance] = useState<L.Map | null>(null);
  const [isSidebarCollapsed, setIsSidebarCollapsed] = useState<boolean>(false);
  const [isReadOnly, setIsReadOnly] = useState<boolean>(false);
  const [resolutionWarning, setResolutionWarning] = useState<string | null>(null);
  // Session photo markers: unified via get_photos, shared by map + gallery + layers.
  const { markers, scopeKey } = useSessionImageMarkers();
  // Saved orthomosaics: shared between SavedOrthoImageLayer and AOI right-click matching.
  const orthoImages = useOrthoImages();
  // Per-photo visibility, toggled from the Layers panel (resets when project/session changes).
  const [hiddenPhotoIds, setHiddenPhotoIds] = useState<ReadonlySet<string>>(() => new Set());
  const [prevScopeKey, setPrevScopeKey] = useState(scopeKey);
  if (prevScopeKey !== scopeKey) {
    setPrevScopeKey(scopeKey);
    setHiddenPhotoIds(new Set());
  }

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
    markers,
    hiddenPhotoIds,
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

  useEffect(() => {
    const handleImageSaved = (e: Event) => {
      const customEvent = e as CustomEvent<StoredImageMetadata>;
      const meta = customEvent.detail;
      if (meta?.display_dimensions) {
        const [w, h] = meta.display_dimensions;
        if (Math.max(w, h) < 2048) {
          setResolutionWarning(
            `Resolusi tampilan citra "${meta.filename}" dibatasi ke ${w}×${h} px (< 2.048 px) untuk mematuhi batas ukuran memori. Detail pada zoom tinggi mungkin berkurang.`,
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

  const handleAnnotationsChange = useCallback(
    (newAnnotations: AnnotationFeature[]) => {
      setAnnotations(newAnnotations);
      onAnnotationsChange?.(newAnnotations);
    },
    [onAnnotationsChange],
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
            ⚠️ <strong>Mode Hanya-Baca:</strong> Aplikasi dibuka sebagai instansi sekunder.
            Modifikasi data storage dinonaktifkan demi perlindungan file.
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
            title="Tutup peringatan"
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
              markers={markers}
              hiddenPhotoIds={hiddenPhotoIds}
              onTogglePhotoHidden={handleTogglePhotoHidden}
              onAnnotationsChange={handleAnnotationsChange}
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
              layers={layers}
              annotations={annotations}
              markers={markers}
              orthoImages={orthoImages}
              markerScopeKey={scopeKey}
              hiddenPhotoIds={hiddenPhotoIds}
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
            Menyiapkan potongan sub-citra orthomosaic untuk AOI...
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
