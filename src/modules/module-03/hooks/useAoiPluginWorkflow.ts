import { useCallback, useState } from "react";
import * as L from "leaflet";
import { formatErrorMessage } from "../../../component_plugin_manager/pluginCommands";
import type { PluginExecutionTarget } from "../../../component_plugin_manager/PluginExecutionModal";
import type { PluginSummary, StandardJobResult } from "../../../types/plugin";
import { findImageryForAoi, type AoiMatchedImagery } from "../lib/aoiImageryMatcher";
import { showToast } from "../lib/toaster";
import type { AoiContextMenuRequest } from "../organisms/SavedAoiLayer";
import { prepareAoiOrthoClip, publishPluginRun } from "../services/api";
import { isTurned, photoFrame, polygonToPhotoFrame } from "../lib/photoFootprint";
import type { AoiFeature } from "../types/aoi";
import type { DroneImageMetadata } from "../types/marker";
import type { StoredImageMetadata } from "../types/storage";
import { translate } from "../../../lib/i18n";

export interface AoiPluginExecutionSession {
  aoi: AoiFeature;
  imagery: AoiMatchedImagery;
  plugin: PluginSummary;
  target: PluginExecutionTarget;
}

export interface UseAoiPluginWorkflowParams {
  map: L.Map | null;
  activeProjectId?: string | null;
  markers: ReadonlyArray<DroneImageMetadata>;
  hiddenPhotoIds?: ReadonlySet<string>;
  orthoImages: ReadonlyArray<StoredImageMetadata>;
}

/**
 * Workflow orchestrator for AOI right-click -> plugin selection -> target preparation (session photo / ortho clip)
 * -> execution via PluginExecutionModal -> automatic publishing of the result layer to the Module 03 map.
 */
export function useAoiPluginWorkflow({
  map,
  activeProjectId = null,
  markers,
  hiddenPhotoIds,
  orthoImages,
}: UseAoiPluginWorkflowParams) {
  const [contextMenuRequest, setContextMenuRequest] = useState<AoiContextMenuRequest | null>(null);
  const [isPreparingClip, setIsPreparingClip] = useState(false);
  const [executionSession, setExecutionSession] = useState<AoiPluginExecutionSession | null>(null);

  const handleOpenContextMenu = useCallback((request: AoiContextMenuRequest) => {
    setContextMenuRequest(request);
  }, []);

  const handleDismissContextMenu = useCallback(() => {
    setContextMenuRequest(null);
  }, []);

  /** Triggers the same context popup from the "Analyze" button on an AOI card in the sidebar. */
  const handleAnalyzeAoiFromCard = useCallback(
    (aoi: AoiFeature, anchorRect?: DOMRect) => {
      const matchedImagery = findImageryForAoi(aoi, markers, hiddenPhotoIds, orthoImages);
      const outerRing = aoi.geometry.coordinates[0] ?? [];
      const firstCoord = outerRing[0] ?? [0, 0];
      const clientX = anchorRect ? anchorRect.right + 8 : 400;
      const clientY = anchorRect ? anchorRect.top : 140;

      setContextMenuRequest({
        aoi,
        matchedImagery,
        clientX,
        clientY,
        latlng: [firstCoord[1], firstCoord[0]],
      });
    },
    [hiddenPhotoIds, markers, orthoImages],
  );

  const handleSelectPlugin = useCallback(
    async (aoi: AoiFeature, imagery: AoiMatchedImagery, plugin: PluginSummary) => {
      setContextMenuRequest(null);

      const aoiPayload = {
        type: "geojson_polygon",
        geometry: aoi.geometry,
      };

      if (imagery.kind === "orthomosaic") {
        const outerRing = aoi.geometry.coordinates[0];
        if (!outerRing || outerRing.length < 3) {
          void showToast(translate("m03.aoiRun.invalidGeometry"), "danger");
          return;
        }

        setIsPreparingClip(true);
        try {
          const clip = await prepareAoiOrthoClip({
            orthoId: imagery.id,
            aoiId: aoi.properties.aoi_id,
            polygonCoords: outerRing,
          });

          const target: PluginExecutionTarget = {
            imagePath: clip.clippedImagePath,
            mimeType: clip.mimeType,
            aoi: aoiPayload,
            extraParameters: {
              image_bounds: clip.bounds,
            },
            metadata: {
              resolution: [clip.width, clip.height],
              gps: {
                lat: clip.centerLat,
                lon: clip.centerLon,
              },
              gsd_m: clip.gsdM > 0 ? clip.gsdM : undefined,
              georeference: {
                crs: "EPSG:4326",
                bounds: clip.bounds,
              },
            },
            contextSummary: {
              aoiName: aoi.properties.name || aoi.properties.aoi_id,
              imageName: imagery.label,
              sourceType: "orthomosaic",
            },
          };

          setExecutionSession({ aoi, imagery, plugin, target });
        } catch (err) {
          void showToast(
            translate("m03.aoiRun.clipFailed", { error: formatErrorMessage(err) }),
            "danger",
          );
        } finally {
          setIsPreparingClip(false);
        }
        return;
      }

      // Source = Session photo (Module 01)
      const imagePath = imagery.marker.file_path;
      if (!imagePath) {
        void showToast(translate("m03.aoiRun.noPhotoPath"), "danger");
        return;
      }

      // Plugins map pixels onto the photo's unrotated `image_bounds` box, so a
      // photo turned by its heading gets the AOI moved into that frame; the
      // output is turned back when it is published.
      const frame = imagery.bounds ? photoFrame(imagery.marker) : null;
      const turned = isTurned(frame) ? frame : undefined;
      const target: PluginExecutionTarget = {
        imagePath,
        imageId: imagery.marker.image_id,
        sessionId: imagery.marker.session_id ?? undefined,
        mimeType: imagery.mimeType,
        aoi: turned
          ? {
              type: "geojson_polygon",
              geometry: {
                ...aoi.geometry,
                coordinates: polygonToPhotoFrame(aoi.geometry.coordinates, turned),
              },
            }
          : aoiPayload,
        extraParameters: imagery.bounds ? { image_bounds: imagery.bounds } : undefined,
        photoFrame: turned,
        contextSummary: {
          aoiName: aoi.properties.name || aoi.properties.aoi_id,
          imageName: imagery.label,
          sourceType: "session_photo",
        },
      };

      setExecutionSession({ aoi, imagery, plugin, target });
    },
    [],
  );

  const handleExecutionClose = useCallback(() => {
    setExecutionSession(null);
  }, []);

  const handleExecutionSuccess = useCallback(
    async (result: StandardJobResult) => {
      const current = executionSession;
      if (!current) return;

      const { aoi, plugin, target } = current;
      const aoiLabel = aoi.properties.name || aoi.properties.aoi_id;

      try {
        const savedLayers = await publishPluginRun({
          result,
          layerName: `${plugin.name} · ${aoiLabel}`,
          imageId: target.imageId ?? null,
          projectId: activeProjectId ?? aoi.properties.project_id ?? null,
          sessionId: target.sessionId ?? null,
          pluginId: plugin.id,
          aoiId: aoi.properties.aoi_id,
          aoiName: aoiLabel,
          photoFrame: target.photoFrame ?? null,
        });

        const msg =
          savedLayers.length === 1
            ? translate("m03.aoiRun.doneOne", {
                plugin: plugin.name,
                layer: savedLayers[0].layer_name,
              })
            : translate("m03.aoiRun.doneMany", { plugin: plugin.name, count: savedLayers.length });
        void showToast(msg, "success");
      } catch (err) {
        void showToast(
          translate("m03.aoiRun.publishFailed", {
            plugin: plugin.name,
            error: formatErrorMessage(err),
          }),
          "warning",
        );
      }
    },
    [activeProjectId, executionSession],
  );

  const handleFocusAoi = useCallback(
    (aoi: AoiFeature) => {
      if (!map) return;
      const outerRing = aoi.geometry.coordinates[0];
      if (!outerRing || outerRing.length < 3) return;
      const latLngs = outerRing.map(([lng, lat]) => [lat, lng] as [number, number]);
      map.fitBounds(L.latLngBounds(latLngs), { padding: [48, 48], maxZoom: 19 });
    },
    [map],
  );

  const handleOpenAoiTab = useCallback(() => {
    window.dispatchEvent(new CustomEvent("open-aoi-tab"));
  }, []);

  return {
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
  };
}
