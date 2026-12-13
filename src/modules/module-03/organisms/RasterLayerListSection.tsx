import React, { useRef, useState } from "react";
import { Button, NonIdealState, Tooltip, Tag, InputGroup } from "@blueprintjs/core";
import type { LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { LayerItem } from "../molecules/LayerItem";
import { FLIGHT_PHOTOS_LAYER_ID } from "../config/mapConfig";
import { useI18n } from "../../../lib/i18n";

export interface RasterLayerListSectionProps {
  visibleLayers: LayerState[];
  onToggleVisibility: (layer: LayerState) => void;
  onOpacityChange: (layer: LayerState, value: number) => void;
  /** Moves a layer to `targetIndex` of `visibleLayers` (counted without the moved layer). */
  onReorder?: (layerId: string, targetIndex: number) => void;
  markers?: ReadonlyArray<DroneImageMetadata>;
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
}

export const RasterLayerListSection: React.FC<RasterLayerListSectionProps> = ({
  visibleLayers,
  onToggleVisibility,
  onOpacityChange,
  onReorder,
  markers,
  hiddenPhotoIds,
  onTogglePhotoHidden,
}) => {
  const { t } = useI18n();
  const itemRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  // Pointer-driven drag (HTML5 drag-and-drop is unreliable inside the Tauri webview,
  // whose native file-drop handler can swallow drag events).
  const [drag, setDrag] = useState<{
    layerId: string;
    startY: number;
    offsetY: number;
    targetIndex: number;
    originIndex: number;
  } | null>(null);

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
  const [isPhotoListOpen, setIsPhotoListOpen] = useState(false);
  const [photoFilter, setPhotoFilter] = useState("");

  const photoList = markers ?? [];
  const hiddenPhotoCount = photoList.filter((m) => hiddenPhotoIds?.has(m.image_id)).length;
  const query = photoFilter.trim().toLowerCase();
  const filteredPhotoList = query
    ? photoList.filter((m) => m.file_name.toLowerCase().includes(query))
    : photoList;
  const showPhotoList =
    photoList.length > 0 && visibleLayers.some((l) => l.layer_id === FLIGHT_PHOTOS_LAYER_ID);

  return (
    <div>
      {/* Layer List */}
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
            // Position of this layer among the non-dragged ones, for the drop marker.
            const restIndex =
              drag && index > visibleLayers.findIndex((l) => l.layer_id === drag.layerId)
                ? index - 1
                : index;
            const showMarker =
              drag !== null &&
              !isDragging &&
              drag.targetIndex !== drag.originIndex &&
              restIndex === drag.targetIndex;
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
                  />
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

      {/* Daftar Per-Foto (Anak Layer Flight Photos) */}
      {showPhotoList && (
        <div
          style={{
            marginBottom: "16px",
            padding: "12px 16px 16px",
            background: "var(--color-gallery-white)",
            borderRadius: "var(--radius-cards)",
            boxShadow: "var(--shadow-subtle)",
          }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "8px",
            }}
          >
            <Button
              minimal
              small
              icon={isPhotoListOpen ? "chevron-down" : "chevron-right"}
              text={t("m03.raster.flightPhotos", { count: photoList.length })}
              style={{ fontWeight: 600, paddingLeft: 0 }}
              onClick={() => setIsPhotoListOpen((open) => !open)}
            />
            {hiddenPhotoCount > 0 && (
              <Tag
                minimal
                round
                style={{
                  background: "var(--color-control-gray)",
                  color: "var(--color-slate)",
                  fontSize: "10px",
                  fontWeight: 600,
                }}
              >
                {t("m03.raster.hidden", { count: hiddenPhotoCount })}
              </Tag>
            )}
          </div>

          {isPhotoListOpen && (
            <>
              <InputGroup
                small
                fill
                leftIcon="search"
                placeholder={t("m03.raster.filterPlaceholder")}
                value={photoFilter}
                onChange={(event) => setPhotoFilter(event.target.value)}
                style={{ margin: "8px 0" }}
              />
              {hiddenPhotoCount > 0 && (
                <Button
                  minimal
                  small
                  text={t("m03.raster.showAll")}
                  onClick={() => {
                    for (const photo of photoList) {
                      if (hiddenPhotoIds?.has(photo.image_id)) {
                        onTogglePhotoHidden?.(photo.image_id);
                      }
                    }
                  }}
                  style={{ marginBottom: "6px" }}
                />
              )}
              <div style={{ maxHeight: "280px", overflowY: "auto" }}>
                {filteredPhotoList.length === 0 ? (
                  <div style={{ fontSize: "11px", color: "var(--color-slate)" }}>
                    {t("m03.raster.noMatch")}
                  </div>
                ) : (
                  filteredPhotoList.map((photo) => {
                    const isHidden = hiddenPhotoIds?.has(photo.image_id) ?? false;
                    return (
                      <div
                        key={photo.image_id}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: "8px",
                          padding: "4px 0",
                          borderBottom: "1px solid var(--color-hairline-silver)",
                        }}
                      >
                        <span
                          title={photo.file_name}
                          style={{
                            flex: 1,
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                            fontSize: "11px",
                            fontFamily: "monospace",
                            color: isHidden ? "var(--color-slate)" : "var(--color-ink)",
                          }}
                        >
                          {photo.file_name}
                        </span>
                        <Tooltip
                          content={isHidden ? t("m03.raster.showPhoto") : t("m03.raster.hidePhoto")}
                          placement="top"
                        >
                          <Button
                            minimal
                            small
                            icon={isHidden ? "eye-off" : "eye-open"}
                            style={{
                              color: isHidden ? "var(--color-slate)" : "var(--color-apple-blue)",
                            }}
                            onClick={() => onTogglePhotoHidden?.(photo.image_id)}
                          />
                        </Tooltip>
                      </div>
                    );
                  })
                )}
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
};
