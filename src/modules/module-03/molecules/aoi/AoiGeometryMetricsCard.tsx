import React from "react";
import { Button, Icon } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

interface AoiGeometryMetricsCardProps {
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
          color: "var(--text-muted)",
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
              background: "var(--success-tint)",
              border: "1px solid var(--success-border)",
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
                  color: "var(--success-text)",
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                }}
              >
                <Icon icon="tick-circle" size={14} color="var(--success-text)" />
                <span>{t("m03.aoi.geometry.ready")}</span>
              </div>
              <div style={{ fontSize: "11px", color: "var(--success-text)", marginTop: "2px" }}>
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
                background: "var(--surface)",
                color: "var(--success-text)",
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
              background: "var(--surface-muted)",
              border: "1px dashed var(--border-strong)",
              borderRadius: "12px",
              padding: "16px 14px",
              textAlign: "center",
            }}
          >
            <div style={{ fontSize: "12px", color: "var(--text-muted)", marginBottom: "10px" }}>
              {t("m03.aoi.geometry.notSet")}
            </div>
            <Button
              minimal
              icon="draw"
              text={t("m03.aoi.geometry.draw")}
              onClick={onStartDrawOnMap}
              disabled={disabled}
              style={{
                background: "var(--surface-inverse)",
                color: "var(--text-inverse)",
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
            background: "var(--surface-muted)",
            border: "1px solid var(--border)",
            borderRadius: "12px",
            padding: "12px 14px",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "10px",
          }}
        >
          <div>
            <div style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-body)" }}>
              {t("m03.aoi.geometry.attached")}
            </div>
            <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>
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
              background: "var(--surface-inverse)",
              color: "var(--text-inverse)",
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
