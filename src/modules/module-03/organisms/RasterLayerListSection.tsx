import React, { useRef, useState } from "react";
import { NonIdealState } from "@blueprintjs/core";
import type { AoiFeature } from "../types/aoi";
import type { AnnotationFeature, LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { LayerItem } from "../molecules/LayerItem";
import { SessionPhotoSublist } from "../molecules/SessionPhotoSublist";
import {
  SessionFeatureSublist,
  type SessionFeatureSublistItem,
} from "../molecules/SessionFeatureSublist";
import { parseFlightSessionLayerId, sessionAccentColor } from "../lib/sessionLayers";
import { parseAnnotationSessionLayerId, parseAoiSessionLayerId } from "../lib/sessionOverlays";
import { ANNOTATIONS_LAYER_ID, AOI_LAYER_ID } from "../lib/layerOrder";
import { useI18n } from "../../../lib/i18n";

export interface RasterLayerListSectionProps {
  visibleLayers: LayerState[];
  onToggleVisibility: (layer: LayerState) => void;
  onOpacityChange: (layer: LayerState, value: number) => void;
  /** Moves a layer to `targetIndex` of `visibleLayers` (counted without the moved layer). */
  onReorder?: (layerId: string, targetIndex: number) => void;
  markersBySession?: ReadonlyMap<string, ReadonlyArray<DroneImageMetadata>>;
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
  aoisByLayerId?: ReadonlyMap<string, ReadonlyArray<AoiFeature>>;
  hiddenAoiIds?: ReadonlySet<string>;
  onToggleAoiHidden?: (aoiId: string) => void;
  annotationsByLayerId?: ReadonlyMap<string, ReadonlyArray<AnnotationFeature>>;
  hiddenAnnotationIds?: ReadonlySet<string>;
  onToggleAnnotationHidden?: (annotationId: string) => void;
}

export const RasterLayerListSection: React.FC<RasterLayerListSectionProps> = ({
  visibleLayers,
  onToggleVisibility,
  onOpacityChange,
  onReorder,
  markersBySession,
  hiddenPhotoIds,
  onTogglePhotoHidden,
  aoisByLayerId,
  hiddenAoiIds,
  onToggleAoiHidden,
  annotationsByLayerId,
  hiddenAnnotationIds,
  onToggleAnnotationHidden,
}) => {
  const { t } = useI18n();
  const itemRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const [expandedLayerIds, setExpandedLayerIds] = useState<ReadonlySet<string>>(() => new Set());

  // Pointer-driven drag (HTML5 drag-and-drop is unreliable inside the Tauri webview,
  // whose native file-drop handler can swallow drag events).
  const [drag, setDrag] = useState<{
    layerId: string;
    startY: number;
    offsetY: number;
    targetIndex: number;
    originIndex: number;
  } | null>(null);

  const toggleLayerExpanded = (layerId: string) => {
    setExpandedLayerIds((prev) => {
      const next = new Set(prev);
      if (next.has(layerId)) {
        next.delete(layerId);
      } else {
        next.add(layerId);
      }
      return next;
    });
  };

  /** Drop index among the other layers: how many of them sit above the pointer. */
  const dropIndexAt = (layerId: string, clientY: number): number =>
    visibleLayers
      .filter((l) => l.layer_id !== layerId)
      .filter((l) => {
        const rect = itemRefs.current.get(l.layer_id)?.getBoundingClientRect();
        return rect !== undefined && rect.top + rect.height / 2 < clientY;
      }).length;

  const handleProps = (
    layerId: string,
    index: number,
  ): React.ButtonHTMLAttributes<HTMLButtonElement> | undefined =>
    onReorder && visibleLayers.length > 1
      ? {
          onPointerDown: (event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            setDrag({
              layerId,
              startY: event.clientY,
              offsetY: 0,
              targetIndex: index,
              originIndex: index,
            });
          },
          onPointerMove: (event) => {
            if (!drag || drag.layerId !== layerId) return;
            setDrag({
              ...drag,
              offsetY: event.clientY - drag.startY,
              targetIndex: dropIndexAt(layerId, event.clientY),
            });
          },
          onPointerUp: (event) => {
            if (!drag || drag.layerId !== layerId) return;
            event.currentTarget.releasePointerCapture(event.pointerId);
            if (drag.targetIndex !== drag.originIndex) {
              onReorder(layerId, drag.targetIndex);
            }
            setDrag(null);
          },
          onPointerCancel: () => setDrag(null),
          onKeyDown: (event) => {
            const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
            if (step === 0) return;
            event.preventDefault();
            const next = index + step;
            if (next >= 0 && next < visibleLayers.length) {
              onReorder(layerId, next);
            }
          },
        }
      : undefined;

  /** Thin drop marker shown above the layer that the dragged one will land before. */
  const dropMarker = (
    <div style={{ position: "relative", height: 0 }}>
      <div
        style={{
          position: "absolute",
          left: "8px",
          right: "8px",
          top: "-8px",
          height: "3px",
          borderRadius: "2px",
          background: "var(--color-apple-blue, #007aff)",
        }}
      />
    </div>
  );

  return (
    <div>
      {visibleLayers.length === 0 ? (
        <NonIdealState
          icon="layers"
          title={t("m03.raster.noLayers")}
          description={t("m03.raster.noLayersInCategory")}
        />
      ) : (
        <>
          {onReorder && visibleLayers.length > 1 && (
            <div style={{ fontSize: "11px", color: "#64748b", margin: "0 0 8px 2px" }}>
              {t("m03.layer.orderHint")}
            </div>
          )}
          {visibleLayers.map((layer, index) => {
            const isDragging = drag?.layerId === layer.layer_id;
            const restIndex =
              drag && index > visibleLayers.findIndex((l) => l.layer_id === drag.layerId)
                ? index - 1
                : index;
            const showMarker =
              drag !== null &&
              !isDragging &&
              drag.targetIndex !== drag.originIndex &&
              restIndex === drag.targetIndex;

            const flightSid = parseFlightSessionLayerId(layer.layer_id);
            const aoiSid = parseAoiSessionLayerId(layer.layer_id);
            const annSid = parseAnnotationSessionLayerId(layer.layer_id);
            const isAoiCard = Boolean(aoiSid) || layer.layer_id === AOI_LAYER_ID;
            const isAnnCard = Boolean(annSid) || layer.layer_id === ANNOTATIONS_LAYER_ID;

            const sessionPhotos = flightSid ? (markersBySession?.get(flightSid) ?? []) : [];
            const groupAois = isAoiCard ? (aoisByLayerId?.get(layer.layer_id) ?? []) : [];
            const groupAnns = isAnnCard ? (annotationsByLayerId?.get(layer.layer_id) ?? []) : [];

            const hiddenPhotoCount = sessionPhotos.filter((p) =>
              hiddenPhotoIds?.has(p.image_id),
            ).length;
            const hiddenAoiCount = groupAois.filter((a) =>
              hiddenAoiIds?.has(a.properties.aoi_id),
            ).length;
            const hiddenAnnCount = groupAnns.filter((ann) =>
              hiddenAnnotationIds?.has(ann.id || ann.annotation_id || ""),
            ).length;

            const subtitleMeta = flightSid
              ? hiddenPhotoCount > 0
                ? `${t("m03.session.photoCount", { count: sessionPhotos.length })} · ${t("m03.raster.hidden", { count: hiddenPhotoCount })}`
                : t("m03.session.photoCount", { count: sessionPhotos.length })
              : isAoiCard && groupAois.length > 0
                ? hiddenAoiCount > 0
                  ? `${t("m03.aoi.areaCount", { count: groupAois.length })} · ${t("m03.raster.hidden", { count: hiddenAoiCount })}`
                  : t("m03.aoi.areaCount", { count: groupAois.length })
                : isAnnCard && groupAnns.length > 0
                  ? hiddenAnnCount > 0
                    ? `${t("m03.ann.count", { count: groupAnns.length })} · ${t("m03.raster.hidden", { count: hiddenAnnCount })}`
                    : t("m03.ann.count", { count: groupAnns.length })
                  : undefined;

            const accentColor = flightSid
              ? sessionAccentColor(flightSid)
              : aoiSid
                ? sessionAccentColor(aoiSid)
                : annSid
                  ? sessionAccentColor(annSid)
                  : layer.layer_id === AOI_LAYER_ID
                    ? "#007aff"
                    : layer.layer_id === ANNOTATIONS_LAYER_ID
                      ? "#f59e0b"
                      : undefined;

            const aoiSublistItems: SessionFeatureSublistItem[] = groupAois.map((aoi) => ({
              id: aoi.properties.aoi_id,
              label: aoi.properties.name || aoi.properties.aoi_id,
              badge: aoi.properties.aoi_type || undefined,
            }));

            const annSublistItems: SessionFeatureSublistItem[] = groupAnns.map((ann) => ({
              id: ann.id || ann.annotation_id || "",
              label: ann.text || ann.id,
              badge: ann.geometry.type,
            }));

            const canExpand =
              (Boolean(flightSid) && sessionPhotos.length > 0) ||
              (isAoiCard && aoiSublistItems.length > 0) ||
              (isAnnCard && annSublistItems.length > 0);
            const isExpanded = expandedLayerIds.has(layer.layer_id);

            return (
              <React.Fragment key={layer.layer_id}>
                {showMarker && dropMarker}
                <div
                  ref={(el) => {
                    if (el) itemRefs.current.set(layer.layer_id, el);
                    else itemRefs.current.delete(layer.layer_id);
                  }}
                  style={
                    isDragging
                      ? {
                          position: "relative",
                          zIndex: 2,
                          transform: `translateY(${drag.offsetY}px)`,
                        }
                      : undefined
                  }
                >
                  <LayerItem
                    layer={layer}
                    onToggleVisibility={onToggleVisibility}
                    onOpacityChange={onOpacityChange}
                    dragHandleProps={handleProps(layer.layer_id, index)}
                    isDragging={isDragging}
                    accentColor={accentColor}
                    subtitleMeta={subtitleMeta}
                    isExpanded={isExpanded}
                    onToggleExpand={
                      canExpand ? () => toggleLayerExpanded(layer.layer_id) : undefined
                    }
                  >
                    {flightSid && sessionPhotos.length > 0 && (
                      <SessionPhotoSublist
                        photos={sessionPhotos}
                        hiddenPhotoIds={hiddenPhotoIds}
                        onTogglePhotoHidden={onTogglePhotoHidden}
                      />
                    )}
                    {isAoiCard && aoiSublistItems.length > 0 && (
                      <SessionFeatureSublist
                        items={aoiSublistItems}
                        hiddenIds={hiddenAoiIds}
                        onToggleHidden={onToggleAoiHidden}
                        accentColor={accentColor}
                      />
                    )}
                    {isAnnCard && annSublistItems.length > 0 && (
                      <SessionFeatureSublist
                        items={annSublistItems}
                        hiddenIds={hiddenAnnotationIds}
                        onToggleHidden={onToggleAnnotationHidden}
                        accentColor={accentColor}
                      />
                    )}
                  </LayerItem>
                </div>
              </React.Fragment>
            );
          })}
          {drag !== null &&
            drag.targetIndex !== drag.originIndex &&
            drag.targetIndex >= visibleLayers.length - 1 && (
              <div style={{ marginTop: "-4px", marginBottom: "12px" }}>{dropMarker}</div>
            )}
        </>
      )}
    </div>
  );
};
