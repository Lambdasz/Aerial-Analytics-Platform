import React from "react";
import { Button, Tooltip } from "@blueprintjs/core";
import type { AnnotationFeature } from "../../types/layer";
import { GeomTypePill } from "../../atoms/GeomTypePill";
import { useI18n } from "../../../../lib/i18n";

interface AnnotationCardItemProps {
  annotation: AnnotationFeature;
  isEditing: boolean;
  hasMap: boolean;
  onFocus: (annotation: AnnotationFeature) => void;
  onEdit: (annotation: AnnotationFeature) => void;
  onDelete: (id: string) => void;
}

export const AnnotationCardItem: React.FC<AnnotationCardItemProps> = ({
  annotation,
  isEditing,
  hasMap,
  onFocus,
  onEdit,
  onDelete,
}) => {
  const { t } = useI18n();
  const { geometry, annotation_id, id, text } = annotation;
  const targetId = id || annotation_id || "";

  let metaText = "";
  if (geometry.type === "Point") {
    const [lng, lat] = geometry.coordinates;
    metaText = `${lat.toFixed(6)}, ${lng.toFixed(6)}`;
  } else if (geometry.type === "LineString") {
    const len = annotation.calculated_length_m ?? 0;
    const lenStr = len >= 1000 ? `${(len / 1000).toFixed(2)} km` : `${len.toFixed(0)} m`;
    metaText = `${t("m03.ann.points", { count: geometry.coordinates.length })} • ${lenStr}`;
  } else if (geometry.type === "Polygon") {
    const ring = (geometry.coordinates[0] || []) as [number, number][];
    const area = annotation.calculated_area_sq_m ?? 0;
    const areaStr = area >= 10000 ? `${(area / 10000).toFixed(2)} ha` : `${area.toFixed(0)} m²`;
    metaText = `${t("m03.ann.corners", { count: ring.length })} • ${areaStr}`;
  }

  return (
    <div
      style={{
        padding: "14px 16px",
        background: "var(--surface)",
        borderRadius: "16px",
        boxShadow: isEditing
          ? "0 4px 20px -2px rgba(15, 23, 42, 0.12), 0 0 0 1.5px var(--text)"
          : "0 2px 12px -2px rgba(0, 0, 0, 0.05), 0 1px 3px rgba(0, 0, 0, 0.02)",
        border: "none",
        boxSizing: "border-box",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "flex-start",
          justifyContent: "space-between",
          gap: "8px",
        }}
      >
        <div style={{ minWidth: 0, flex: 1 }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "6px",
              marginBottom: "4px",
            }}
          >
            <GeomTypePill geomType={geometry.type} translateLabel />
            <div
              style={{
                fontWeight: 600,
                fontSize: "13px",
                color: "var(--text)",
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
              title={text}
            >
              {text}
            </div>
          </div>

          <div
            style={{
              fontSize: "11px",
              color: "var(--text-muted)",
              fontFamily: "monospace",
            }}
          >
            {metaText}
          </div>
        </div>

        <div style={{ display: "flex", gap: "4px", flexShrink: 0 }}>
          {hasMap && (
            <Tooltip content={t("m03.ann.focusTip")} placement="top">
              <Button
                minimal
                small
                icon="locate"
                style={{ color: "var(--text-muted)", borderRadius: "6px" }}
                onClick={() => onFocus(annotation)}
              />
            </Tooltip>
          )}
          <Tooltip content={t("m03.ann.editTip")} placement="top">
            <Button
              minimal
              small
              icon="edit"
              style={{
                color: isEditing ? "var(--text)" : "var(--text-muted)",
                background: isEditing ? "var(--surface-chip)" : "transparent",
                borderRadius: "6px",
              }}
              onClick={() => onEdit(annotation)}
            />
          </Tooltip>
          <Tooltip content={t("m03.ann.deleteTip")} placement="top">
            <Button
              minimal
              small
              icon="trash"
              style={{ color: "var(--text-muted)", borderRadius: "6px" }}
              onClick={() => onDelete(targetId)}
            />
          </Tooltip>
        </div>
      </div>
    </div>
  );
};
