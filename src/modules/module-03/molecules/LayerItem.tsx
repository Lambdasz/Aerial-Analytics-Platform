import React from "react";
import { Icon } from "@blueprintjs/core";
import type { LayerState } from "../types/layer";
import { TactileToggle } from "../atoms/TactileToggle";
import { LayerOpacitySlider } from "./LayerOpacitySlider";
import { FLIGHT_PHOTOS_LAYER_ID } from "../config/mapConfig";
import { formatCategoryLabel } from "../lib/layerCategory";
import { useI18n } from "../../../lib/i18n";

export interface LayerItemProps {
  layer: LayerState;
  onToggleVisibility: (layer: LayerState) => void;
  onOpacityChange: (layer: LayerState, opacity: number) => void;
  /** Props for the drag handle; when absent the layer cannot be reordered. */
  dragHandleProps?: React.ButtonHTMLAttributes<HTMLButtonElement>;
  /** True while this layer is being dragged. */
  isDragging?: boolean;
}

export const LayerItem: React.FC<LayerItemProps> = ({
  layer,
  onToggleVisibility,
  onOpacityChange,
  dragHandleProps,
  isDragging = false,
}) => {
  const { t } = useI18n();
  if (
    layer?.category === "Base Maps" ||
    layer?.layer_id === "base_osm" ||
    layer?.layer_name?.toLowerCase().includes("base map")
  ) {
    return null;
  }

  // Format layer name: shorten raw hexadecimal IDs (e.g. 5d2bcc3ff416f40006cffca8 -> Raster 5d2bcc...)
  const isHexId = /^[a-f0-9]{20,}$/i.test(layer.layer_name);
  const displayName =
    layer.layer_id === FLIGHT_PHOTOS_LAYER_ID
      ? t("m03.layer.flightPhotos")
      : isHexId
        ? `Raster (${layer.layer_name.slice(0, 8)}...)`
        : layer.layer_name;

  return (
    <div
      style={{
        marginBottom: "12px",
        padding: "16px",
        background: "#ffffff",
        borderRadius: "16px",
        border: "none",
        boxShadow: isDragging
          ? "0 12px 28px -6px rgba(15, 23, 42, 0.28), 0 2px 6px rgba(15, 23, 42, 0.12)"
          : "0 2px 12px -2px rgba(0, 0, 0, 0.05), 0 1px 3px rgba(0, 0, 0, 0.02)",
        opacity: isDragging ? 0.92 : 1,
        transition: isDragging ? "box-shadow 0.15s ease" : "all 0.2s cubic-bezier(0.4, 0, 0.2, 1)",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: "10px",
        }}
      >
        {dragHandleProps && (
          <button
            type="button"
            aria-label={t("m03.layer.dragHandle")}
            title={t("m03.layer.dragHandle")}
            {...dragHandleProps}
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
              width: "20px",
              height: "32px",
              margin: "-4px -4px -4px -8px",
              padding: 0,
              border: "none",
              borderRadius: "6px",
              background: "transparent",
              color: "#94a3b8",
              cursor: isDragging ? "grabbing" : "grab",
              touchAction: "none",
              ...dragHandleProps.style,
            }}
          >
            <Icon icon="drag-handle-vertical" size={14} />
          </button>
        )}
        <div style={{ minWidth: 0, flex: 1 }}>
          <div
            style={{
              fontWeight: 600,
              fontSize: "14px",
              color: "#0f172a",
              lineHeight: 1.35,
              // Long names wrap onto further lines instead of being cut off.
              whiteSpace: "normal",
              overflowWrap: "anywhere",
              marginBottom: "4px",
            }}
            title={layer.layer_name}
          >
            {displayName}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
            <span
              style={{
                fontSize: "11px",
                fontWeight: 500,
                color: "#64748b",
              }}
            >
              {formatCategoryLabel(layer.category, t)}
            </span>
          </div>
        </div>

        <TactileToggle
          isChecked={layer.is_visible}
          onToggle={() => {
            onToggleVisibility(layer);
          }}
        />
      </div>

      {/* Opacity */}
      <LayerOpacitySlider
        opacity={layer.opacity}
        isVisible={layer.is_visible}
        onChange={(newOpacity) => {
          onOpacityChange(layer, newOpacity);
        }}
      />
    </div>
  );
};
