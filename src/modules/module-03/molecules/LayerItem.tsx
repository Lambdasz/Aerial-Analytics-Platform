import React from "react";
import { Icon } from "@blueprintjs/core";
import type { LayerState } from "../types/layer";
import { TactileToggle } from "../atoms/TactileToggle";
import { LayerOpacitySlider } from "./LayerOpacitySlider";
import { formatCategoryLabel } from "../lib/layerCategory";
import { useI18n } from "../../../lib/i18n";

interface LayerItemProps {
  layer: LayerState;
  onToggleVisibility: (layer: LayerState) => void;
  onOpacityChange: (layer: LayerState, opacity: number) => void;
  /** Props for the drag handle; when absent the layer cannot be reordered. */
  dragHandleProps?: React.ButtonHTMLAttributes<HTMLButtonElement>;
  /** True while this layer is being dragged. */
  isDragging?: boolean;
  /** Optional color dot shown beside the layer title (used for per-session layers). */
  accentColor?: string;
  /** Optional compact metadata shown beside the category label (e.g. photo count / hidden count). */
  subtitleMeta?: string;
  /** Whether the collapsible body (`children`) is currently expanded. */
  isExpanded?: boolean;
  /** When supplied, renders a Minimize / Maximize (`−` / `+`) toggle button beside ON/OFF. */
  onToggleExpand?: () => void;
  /** Collapsible body rendered inside the card when `isExpanded` is true. */
  children?: React.ReactNode;
}

export const LayerItem: React.FC<LayerItemProps> = ({
  layer,
  onToggleVisibility,
  onOpacityChange,
  dragHandleProps,
  isDragging = false,
  accentColor,
  subtitleMeta,
  isExpanded = false,
  onToggleExpand,
  children,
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
  const displayName = isHexId ? `Raster (${layer.layer_name.slice(0, 8)}...)` : layer.layer_name;

  return (
    <div
      style={{
        marginBottom: "12px",
        padding: "16px",
        background: "var(--surface)",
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
              color: "var(--text-subtle)",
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
              display: "flex",
              alignItems: "center",
              gap: "6px",
              fontWeight: 600,
              fontSize: "14px",
              color: "var(--text)",
              lineHeight: 1.35,
              whiteSpace: "normal",
              overflowWrap: "anywhere",
              marginBottom: "4px",
            }}
            title={layer.layer_name}
          >
            {accentColor && (
              <span
                aria-hidden="true"
                style={{
                  width: "8px",
                  height: "8px",
                  borderRadius: "999px",
                  background: accentColor,
                  flexShrink: 0,
                }}
              />
            )}
            <span>{displayName}</span>
          </div>

          <div
            style={{
              display: "flex",
              alignItems: "center",
              flexWrap: "wrap",
              gap: "6px",
              fontSize: "11px",
              fontWeight: 500,
              color: "var(--text-muted)",
            }}
          >
            <span>{formatCategoryLabel(layer.category, t)}</span>
            {subtitleMeta && (
              <>
                <span aria-hidden="true">·</span>
                <span>{subtitleMeta}</span>
              </>
            )}
          </div>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: "6px", flexShrink: 0 }}>
          {onToggleExpand && (
            <button
              type="button"
              onClick={onToggleExpand}
              aria-expanded={isExpanded}
              aria-label={isExpanded ? t("m03.layer.minimize") : t("m03.layer.maximize")}
              title={isExpanded ? t("m03.layer.minimize") : t("m03.layer.maximize")}
              style={{
                width: "26px",
                height: "26px",
                borderRadius: "8px",
                border: "1px solid var(--border)",
                background: "var(--surface-muted)",
                color: "var(--text)",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                cursor: "pointer",
                padding: 0,
              }}
            >
              <Icon icon={isExpanded ? "minus" : "plus"} size={12} />
            </button>
          )}
          <TactileToggle
            isChecked={layer.is_visible}
            onToggle={() => {
              onToggleVisibility(layer);
            }}
          />
        </div>
      </div>

      {/* Opacity */}
      <LayerOpacitySlider
        opacity={layer.opacity}
        isVisible={layer.is_visible}
        onChange={(newOpacity) => {
          onOpacityChange(layer, newOpacity);
        }}
      />

      {/* Collapsible per-session photo list */}
      {isExpanded && children}
    </div>
  );
};
