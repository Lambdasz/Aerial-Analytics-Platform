import React from "react";
import { Button, Icon } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

export interface AoiGeometryMetricsCardProps {
  isEditing: boolean;
  hasGeometry: boolean;
  formattedArea: string;
  formattedPerim: string;
  onStartDrawOnMap: () => void;
  onStartModifyPolygon: () => void;
  disabled?: boolean;
}

export const AoiGeometryMetricsCard: React.FC<AoiGeometryMetricsCardProps> = ({
  isEditing,
  hasGeometry,
  formattedArea,
  formattedPerim,
  onStartDrawOnMap,
  onStartModifyPolygon,
  disabled = false,
}) => {
  const { t } = useI18n();
  return (
    <div style={{ marginBottom: "14px" }}>
      <div
        style={{
          fontSize: "12px",
          fontWeight: 600,
          color: "#64748b",
          marginBottom: "6px",
        }}
      >
        {t("m03.aoi.geometry.title")}
      </div>

      {!isEditing ? (
        /* Create Mode */
        hasGeometry ? (
          <div
            style={{
              background: "#f0fdf4",
              border: "1px solid #bbf7d0",
              borderRadius: "12px",
              padding: "12px 14px",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "10px",
            }}
          >
            <div>
              <div
                style={{
                  fontSize: "12px",
                  fontWeight: 600,
                  color: "#166534",
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                }}
              >
                <Icon icon="tick-circle" size={14} color="#166534" />
                <span>{t("m03.aoi.geometry.ready")}</span>
              </div>
              <div style={{ fontSize: "11px", color: "#15803d", marginTop: "2px" }}>
                <Rich
                  text={t("m03.aoi.geometry.metrics")}
                  values={{
                    area: <strong>{formattedArea}</strong>,
                    perimeter: <strong>{formattedPerim}</strong>,
                  }}
                />
              </div>
            </div>
            <Button
              minimal
              small
              icon="refresh"
              text={t("m03.aoi.geometry.redraw")}
              onClick={onStartDrawOnMap}
              disabled={disabled}
              style={{
                background: "#ffffff",
                color: "#166534",
                borderRadius: "8px",
                fontWeight: 600,
                fontSize: "11px",
                padding: "4px 10px",
                outline: "none",
                boxShadow: "0 1px 3px rgba(0,0,0,0.06)",
              }}
            />
          </div>
        ) : (
          <div
            style={{
              background: "#f8fafc",
              border: "1px dashed #cbd5e1",
              borderRadius: "12px",
              padding: "16px 14px",
              textAlign: "center",
            }}
          >
            <div style={{ fontSize: "12px", color: "#64748b", marginBottom: "10px" }}>
              {t("m03.aoi.geometry.notSet")}
            </div>
            <Button
              minimal
              icon="draw"
              text={t("m03.aoi.geometry.draw")}
              onClick={onStartDrawOnMap}
              disabled={disabled}
              style={{
                background: "#0f172a",
                color: "#ffffff",
                borderRadius: "8px",
                fontWeight: 600,
                fontSize: "12px",
                padding: "6px 16px",
                outline: "none",
              }}
            />
          </div>
        )
      ) : (
        /* Edit Mode */
        <div
          style={{
            background: "#f8fafc",
            border: "1px solid #f1f5f9",
            borderRadius: "12px",
            padding: "12px 14px",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "10px",
          }}
        >
          <div>
            <div style={{ fontSize: "12px", fontWeight: 600, color: "#334155" }}>
              {t("m03.aoi.geometry.attached")}
            </div>
            <div style={{ fontSize: "11px", color: "#64748b", marginTop: "2px" }}>
              <Rich
                text={t("m03.aoi.geometry.metrics")}
                values={{
                  area: <strong>{formattedArea}</strong>,
                  perimeter: <strong>{formattedPerim}</strong>,
                }}
              />
            </div>
          </div>
          <Button
            minimal
            small
            icon="polygon-filter"
            text={t("m03.aoi.geometry.modify")}
            onClick={onStartModifyPolygon}
            disabled={disabled}
            style={{
              background: "#0f172a",
              color: "#ffffff",
              borderRadius: "8px",
              fontWeight: 600,
              fontSize: "11px",
              padding: "6px 12px",
              outline: "none",
            }}
          />
        </div>
      )}
    </div>
  );
};
