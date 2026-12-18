import React from "react";
import { Button, Icon, Tooltip } from "@blueprintjs/core";
import type { AnnotationGeomType } from "../../types/layer";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

interface AnnotationMapPickControlProps {
  geomType: AnnotationGeomType;
  isPickingLocation: boolean;
  hasGeometry: boolean;
  latitude?: string;
  longitude?: string;
  geometrySummary?: string;
  disabled?: boolean;
  onTogglePickLocation: () => void;
  onClearGeometry: () => void;
}

export const AnnotationMapPickControl: React.FC<AnnotationMapPickControlProps> = ({
  geomType,
  isPickingLocation,
  hasGeometry,
  latitude,
  longitude,
  geometrySummary,
  disabled = false,
  onTogglePickLocation,
  onClearGeometry,
}) => {
  const { t } = useI18n();
  return (
    <div style={{ marginBottom: "14px" }}>
      <div style={{ display: "flex", gap: "8px" }}>
        <Button
          minimal
          icon={isPickingLocation ? "cross" : "locate"}
          text={
            isPickingLocation
              ? geomType === "Point"
                ? t("m03.ann.pick.cancelPoint")
                : geomType === "LineString"
                  ? t("m03.ann.pick.cancelLine")
                  : t("m03.ann.pick.cancelPolygon")
              : hasGeometry
                ? geomType === "Point"
                  ? t("m03.ann.pick.repickPoint")
                  : geomType === "LineString"
                    ? t("m03.ann.pick.redrawLine")
                    : t("m03.ann.pick.redrawPolygon")
                : geomType === "Point"
                  ? t("m03.ann.pick.point")
                  : geomType === "LineString"
                    ? t("m03.ann.pick.line")
                    : t("m03.ann.pick.polygon")
          }
          fill
          onClick={onTogglePickLocation}
          disabled={disabled}
          style={{
            borderRadius: "10px",
            background: isPickingLocation ? "var(--surface-chip)" : "var(--surface-inverse)",
            color: isPickingLocation ? "var(--text)" : "var(--text-inverse)",
            fontWeight: 600,
            padding: "8px 14px",
            fontSize: "12px",
            boxShadow: "none",
          }}
        />
      </div>

      {isPickingLocation && (
        <div
          style={{
            marginTop: "8px",
            background: "var(--surface-muted)",
            borderRadius: "10px",
            padding: "10px 12px",
            display: "flex",
            alignItems: "flex-start",
            gap: "8px",
            fontSize: "12px",
            color: "var(--text-body)",
            lineHeight: 1.45,
          }}
        >
          <Icon
            icon="info-sign"
            size={14}
            color="var(--text-muted)"
            style={{ marginTop: "2px", flexShrink: 0 }}
          />
          <div>
            {geomType === "Point" && (
              <span>
                <Rich
                  text={t("m03.ann.hint.point")}
                  values={{ action: <strong>{t("m03.ann.hint.pointAction")}</strong> }}
                />
              </span>
            )}
            {geomType === "LineString" && (
              <span>
                <Rich
                  text={t("m03.ann.hint.line")}
                  values={{ action: <strong>{t("m03.ann.hint.lineAction")}</strong> }}
                />
              </span>
            )}
            {geomType === "Polygon" && (
              <span>
                <Rich
                  text={t("m03.ann.hint.polygon")}
                  values={{ action: <strong>{t("m03.ann.hint.polygonAction")}</strong> }}
                />
              </span>
            )}
          </div>
        </div>
      )}

      {hasGeometry && !isPickingLocation && (
        <div
          style={{
            marginTop: "8px",
            padding: "8px 12px",
            background: "var(--success-tint)",
            border: "none",
            borderRadius: "10px",
            fontSize: "12px",
            color: "var(--success-text)",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
          }}
        >
          <span>
            {geomType === "Point" && (
              <>
                {t("m03.ann.coordinates")} <strong>{latitude}</strong>, <strong>{longitude}</strong>
              </>
            )}
            {geomType !== "Point" && <strong>{geometrySummary || t("m03.ann.shapeReady")}</strong>}
          </span>
          <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
            <Tooltip content={t("m03.ann.clearShape")} placement="top">
              <Icon
                icon="cross"
                size={13}
                style={{ cursor: "pointer", color: "var(--success-text)" }}
                onClick={onClearGeometry}
              />
            </Tooltip>
            <Tooltip content={t("m03.ann.shapeReadyTip")} placement="top">
              <Icon icon="tick-circle" color="var(--success-text)" size={14} />
            </Tooltip>
          </div>
        </div>
      )}
    </div>
  );
};
