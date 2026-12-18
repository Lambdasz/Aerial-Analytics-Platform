import React from "react";
import { Button, Icon, Tooltip, type IconName } from "@blueprintjs/core";
import type { SpatialResultSummary } from "../types/spatialResult";
import { ResultPhoto } from "./ResultPhoto";
import { isValidHexColor } from "../lib/fieldValidation";
import { useI18n } from "../../../lib/i18n";

interface SpResultCardItemProps {
  item: SpatialResultSummary;
  isSelected: boolean;
  isProcessing: boolean;
  onViewDetail: (item: SpatialResultSummary) => void;
  onFocus: (item: SpatialResultSummary) => void;
  onEdit: (item: SpatialResultSummary) => void;
  onDelete: (item: SpatialResultSummary) => void;
}

function getGeometryIcon(geomType: string): IconName {
  if (geomType === "Point") return "map-marker";
  if (geomType === "Line" || geomType === "LineString") return "timeline-line-chart";
  if (geomType === "ImageOverlay" || geomType === "Overlay") return "media";
  return "polygon-filter";
}

export const SpResultCardItem: React.FC<SpResultCardItemProps> = ({
  item,
  isSelected,
  isProcessing,
  onViewDetail,
  onFocus,
  onEdit,
  onDelete,
}) => {
  const { t } = useI18n();
  const isCorrupted = Boolean(item.is_corrupted);
  const accentColor = isValidHexColor(item.display_color) ? item.display_color : "#22c55e";
  const geomIcon = getGeometryIcon(item.geom_type);
  const hasThumbnail = Boolean(item.thumbnail_url && item.thumbnail_url.trim());

  const geomLabel =
    item.geom_type === "Point"
      ? t("m03.geom.point")
      : item.geom_type === "Polygon"
        ? t("m03.geom.polygon")
        : item.geom_type === "Line" || item.geom_type === "LineString"
          ? t("m03.geom.line")
          : item.geom_type === "ImageOverlay" || item.geom_type === "Overlay"
            ? t("m03.sp.detail.geomOverlay")
            : item.geom_type;

  return (
    <div
      id={`sp-result-card-${item.id}`}
      className={`sp-result-card-item ${isSelected ? "selected" : ""}`}
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: "8px",
        padding: "12px 14px",
        marginBottom: "10px",
        borderRadius: "16px",
        backgroundColor: "var(--surface)",
        border: "none",
        boxShadow: isSelected
          ? "0 8px 24px -4px rgba(0, 0, 0, 0.1), 0 2px 6px rgba(0, 0, 0, 0.04)"
          : "0 2px 12px -2px rgba(0, 0, 0, 0.05), 0 1px 3px rgba(0, 0, 0, 0.02)",
        transition: "all 0.2s cubic-bezier(0.4, 0, 0.2, 1)",
        opacity: isProcessing ? 0.6 : 1,
      }}
    >
      {/* Left: Photo thumbnail (if available) or clean geometry-colored icon badge (without "No Image") */}
      <div style={{ display: "flex", alignItems: "center", gap: "10px", minWidth: 0, flex: 1 }}>
        {hasThumbnail ? (
          <ResultPhoto
            resultId={item.id}
            imageUrl={item.thumbnail_url}
            size="small"
            alt={item.layer_name}
            fallbackIcon={geomIcon}
            fallbackColor={accentColor}
          />
        ) : (
          <div
            style={{
              width: 40,
              height: 40,
              borderRadius: 10,
              background: `${accentColor}18`,
              border: `1px solid ${accentColor}40`,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
            }}
          >
            <Icon icon={geomIcon} size={17} color={accentColor} />
          </div>
        )}

        {/* Main Information */}
        <div style={{ minWidth: 0, flex: 1 }}>
          <div
            style={{
              fontSize: "13px",
              fontWeight: 600,
              whiteSpace: "nowrap",
              overflow: "hidden",
              textOverflow: "ellipsis",
              color: isCorrupted ? "var(--danger-text)" : "var(--text)",
              marginBottom: "3px",
            }}
            title={item.layer_name}
          >
            {item.layer_name || item.id}
          </div>

          <div
            style={{
              display: "flex",
              gap: "5px",
              alignItems: "center",
              flexWrap: "wrap",
            }}
          >
            {isCorrupted ? (
              <span style={{ fontSize: "11px", color: "var(--danger-text)", fontWeight: 500 }}>
                {t("m03.ortho.corrupted")}
              </span>
            ) : (
              <>
                <span style={{ fontSize: "11px", fontWeight: 500, color: "var(--text-muted)" }}>
                  {geomLabel}
                </span>
                <span style={{ fontSize: "11px", color: "var(--text-subtle)" }}>•</span>
                <span style={{ fontSize: "11px", color: "var(--text-subtle)" }}>
                  {t("m03.sp.features", { count: item.feature_count })}
                </span>
                {item.aoi_name && (
                  <span
                    style={{
                      fontSize: "10px",
                      fontWeight: 600,
                      color: "var(--accent-text)",
                      background: "var(--accent-tint)",
                      padding: "1px 5px",
                      borderRadius: "4px",
                      maxWidth: "120px",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                    title={t("m03.sp.aoiBadge", { name: item.aoi_name })}
                  >
                    {item.aoi_name}
                  </span>
                )}
                {item.has_manual_edits && (
                  <span
                    style={{
                      fontSize: "10px",
                      fontWeight: 600,
                      color: "var(--warning-text)",
                      background: "var(--warning-tint)",
                      padding: "1px 5px",
                      borderRadius: "4px",
                    }}
                    title={t("m03.sp.editedTitle")}
                  >
                    {t("m03.sp.edited")}
                  </span>
                )}
              </>
            )}
          </div>
        </div>
      </div>

      {/* Right: Action Buttons (Detail, Focus, Edit, Delete) */}
      <div style={{ display: "flex", gap: "2px", alignItems: "center", flexShrink: 0 }}>
        <Tooltip content={t("m03.sp.detailTip")}>
          <Button
            icon="info-sign"
            minimal
            small
            disabled={isCorrupted || isProcessing}
            style={{ borderRadius: "6px" }}
            aria-label={t("m03.sp.detailBtn")}
            onClick={() => onViewDetail(item)}
          />
        </Tooltip>

        <Tooltip content={t("m03.sp.focusTip")}>
          <Button
            icon="locate"
            minimal
            small
            disabled={isCorrupted || isProcessing}
            style={{ borderRadius: "6px" }}
            onClick={() => onFocus(item)}
          />
        </Tooltip>

        <Tooltip content={t("m03.sp.editTip")}>
          <Button
            icon="edit"
            minimal
            small
            disabled={isCorrupted || isProcessing}
            style={{ borderRadius: "6px" }}
            onClick={() => onEdit(item)}
          />
        </Tooltip>

        <Tooltip content={t("m03.sp.deleteTip")}>
          <Button
            icon="trash"
            minimal
            small
            disabled={isProcessing}
            style={{
              borderRadius: "6px",
              color: "var(--text-muted)",
            }}
            onClick={() => onDelete(item)}
          />
        </Tooltip>
      </div>
    </div>
  );
};
