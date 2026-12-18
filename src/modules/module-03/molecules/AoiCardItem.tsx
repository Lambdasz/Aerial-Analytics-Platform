import React, { useState } from "react";
import { Button, Tooltip } from "@blueprintjs/core";
import type { AoiFeature } from "../types/aoi";
import { formatArea, formatPerimeter } from "../lib/geoJson";
import { useI18n } from "../../../lib/i18n";

interface AoiCardItemProps {
  item: AoiFeature;
  isEditing?: boolean;
  onFocus: (item: AoiFeature) => void;
  onEdit: (item: AoiFeature) => void;
  onDelete: (item: AoiFeature) => void;
  onAnalyze?: (item: AoiFeature, anchorRect?: DOMRect) => void;
}

export const AoiCardItem: React.FC<AoiCardItemProps> = ({
  item,
  isEditing = false,
  onFocus,
  onEdit,
  onDelete,
  onAnalyze,
}) => {
  const { t } = useI18n();
  const [isHovered, setIsHovered] = useState(false);

  return (
    <div
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      style={{
        background: "var(--surface)",
        borderRadius: "16px",
        padding: "14px 16px",
        border: isEditing ? "1.5px solid var(--text)" : "1px solid var(--border)",
        boxShadow: isEditing
          ? "0 4px 20px -2px rgba(15, 23, 42, 0.12)"
          : isHovered
            ? "0 6px 16px -2px rgba(15, 23, 42, 0.08), 0 2px 6px -1px rgba(15, 23, 42, 0.04)"
            : "0 2px 10px -2px rgba(15, 23, 42, 0.05), 0 1px 3px rgba(15, 23, 42, 0.03)",
        transform: isHovered && !isEditing ? "translateY(-2px)" : "translateY(0)",
        transition: "all 0.2s cubic-bezier(0.16, 1, 0.3, 1)",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "flex-start",
          justifyContent: "space-between",
          gap: 12,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: "12px", minWidth: 0, flex: 1 }}>
          {/* Visual Icon Badge */}
          <div
            style={{
              width: "34px",
              height: "34px",
              borderRadius: "10px",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              background: "var(--accent-tint)",
              color: "var(--accent-text)",
              border: "1px solid var(--accent-tint-strong)",
              flexShrink: 0,
            }}
          >
            <svg
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M12 2l8 4.5v11L12 22l-8-4.5v-11L12 2z" />
            </svg>
          </div>

          <div style={{ minWidth: 0, flex: 1 }}>
            <div
              style={{
                fontWeight: 600,
                fontSize: "13.5px",
                color: "var(--text)",
                whiteSpace: "nowrap",
                overflow: "hidden",
                textOverflow: "ellipsis",
                lineHeight: 1.3,
                marginBottom: "2px",
              }}
              title={item.properties.name || t("m03.common.untitled")}
            >
              {item.properties.name || t("m03.common.untitled")}
            </div>
            <div
              style={{
                fontSize: "11px",
                color: "var(--text-muted)",
                fontFamily: "monospace",
              }}
            >
              {item.properties.aoi_id}
            </div>
          </div>
        </div>

        <span
          style={{
            background: "var(--accent-tint)",
            color: "var(--accent-text)",
            border: "1px solid var(--accent-tint-strong)",
            fontSize: "10px",
            fontWeight: 600,
            padding: "2px 8px",
            borderRadius: "6px",
            whiteSpace: "nowrap",
          }}
        >
          {item.properties.aoi_type || t("m03.aoi.defaultType")}
        </span>
      </div>

      {/* Metric information in recessed container */}
      <div
        style={{
          display: "flex",
          gap: "12px",
          fontSize: "11.5px",
          color: "var(--text-muted)",
          marginTop: "10px",
          padding: "8px 10px",
          background: "var(--surface-muted)",
          borderRadius: "8px",
          border: "1px solid var(--border)",
        }}
      >
        <span>
          {t("m03.aoi.card.area")}{" "}
          <strong style={{ color: "var(--text-body)" }}>
            {formatArea(item.properties.calculated_area_sq_m)}
          </strong>
        </span>
        <span style={{ color: "var(--text-subtle)" }}>•</span>
        <span>
          {t("m03.aoi.card.perimeter")}{" "}
          <strong style={{ color: "var(--text-body)" }}>
            {formatPerimeter(item.properties.perimeter_m)}
          </strong>
        </span>
      </div>

      {/* Clean action buttons */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "4px",
          marginTop: "10px",
          justifyContent: "flex-end",
        }}
      >
        {onAnalyze && (
          <Tooltip content={t("m03.aoi.analyzeTip")} placement="top">
            <Button
              minimal
              small
              icon="play"
              text={t("m03.aoi.analyze")}
              style={{
                color: "var(--accent-text)",
                background: "var(--accent-tint)",
                fontSize: "11px",
                fontWeight: 600,
                borderRadius: "8px",
                outline: "none",
              }}
              onClick={(ev) => onAnalyze(item, ev.currentTarget.getBoundingClientRect())}
            />
          </Tooltip>
        )}

        <Tooltip content={t("m03.aoi.focusTip")} placement="top">
          <Button
            minimal
            small
            icon="locate"
            text={t("m03.popup.focus")}
            style={{
              color: "var(--text-body)",
              fontSize: "11px",
              fontWeight: 500,
              borderRadius: "8px",
              outline: "none",
            }}
            onClick={() => onFocus(item)}
          />
        </Tooltip>

        <Tooltip content={t("m03.aoi.editTip")} placement="top">
          <Button
            minimal
            small
            icon="edit"
            text={t("common.edit")}
            style={{
              color: isEditing ? "var(--text)" : "var(--text-body)",
              fontSize: "11px",
              fontWeight: isEditing ? 700 : 500,
              borderRadius: "8px",
              outline: "none",
              background: isEditing ? "var(--surface-chip)" : "transparent",
            }}
            onClick={() => onEdit(item)}
          />
        </Tooltip>

        <Tooltip content={t("m03.aoi.deleteTip")} placement="top">
          <Button
            minimal
            small
            icon="trash"
            style={{
              color: "var(--text-body)",
              fontSize: "11px",
              fontWeight: 500,
              borderRadius: "8px",
              outline: "none",
            }}
            onClick={() => onDelete(item)}
          />
        </Tooltip>
      </div>
    </div>
  );
};
