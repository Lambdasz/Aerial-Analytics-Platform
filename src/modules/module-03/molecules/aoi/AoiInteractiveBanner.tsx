import React from "react";
import { Button, Icon } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";

interface AoiInteractiveBannerProps {
  isDrawing: boolean;
  isModifyingPolygon: boolean;
  onCancelDrawing: () => void;
  onCancelModifyPolygon: () => void;
  onFinishModifyPolygon: () => void;
}

export const AoiInteractiveBanner: React.FC<AoiInteractiveBannerProps> = ({
  isDrawing,
  isModifyingPolygon,
  onCancelDrawing,
  onCancelModifyPolygon,
  onFinishModifyPolygon,
}) => {
  const { t } = useI18n();
  if (isDrawing) {
    return (
      <div
        style={{
          background: "var(--surface-inverse)",
          color: "var(--text-inverse)",
          padding: "14px 16px",
          borderRadius: "14px",
          display: "flex",
          flexDirection: "column",
          gap: "10px",
          boxShadow: "0 4px 16px rgba(15, 23, 42, 0.2)",
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: "8px",
            fontSize: "13px",
            fontWeight: 600,
          }}
        >
          <Icon icon="locate" color="var(--accent-text)" size={16} />
          <span>{t("m03.aoi.banner.drawing")}</span>
        </div>
        <p style={{ fontSize: "11px", color: "var(--text-subtle)", margin: 0, lineHeight: 1.4 }}>
          {t("m03.aoi.banner.drawingHint")}
        </p>
        <Button
          minimal
          small
          text={t("m03.aoi.banner.cancelDraw")}
          icon="cross"
          onClick={onCancelDrawing}
          style={{
            background: "rgba(255, 255, 255, 0.15)",
            color: "var(--text-inverse)",
            borderRadius: "8px",
            fontSize: "11px",
            fontWeight: 600,
            outline: "none",
          }}
        />
      </div>
    );
  }

  if (isModifyingPolygon) {
    return (
      <div
        style={{
          background: "var(--surface-inverse)",
          color: "var(--text-inverse)",
          padding: "14px 16px",
          borderRadius: "14px",
          display: "flex",
          flexDirection: "column",
          gap: "10px",
          boxShadow: "0 4px 16px rgba(15, 23, 42, 0.2)",
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: "8px",
            fontSize: "13px",
            fontWeight: 600,
          }}
        >
          <Icon icon="polygon-filter" color="var(--warning-text)" size={16} />
          <span>{t("m03.aoi.banner.modifying")}</span>
        </div>
        <p style={{ fontSize: "11px", color: "var(--text-subtle)", margin: 0, lineHeight: 1.4 }}>
          {t("m03.aoi.banner.modifyingHint")}
        </p>
        <div style={{ display: "flex", gap: "8px" }}>
          <Button
            minimal
            small
            text={t("common.cancel")}
            icon="cross"
            onClick={onCancelModifyPolygon}
            style={{
              background: "rgba(255, 255, 255, 0.15)",
              color: "var(--text-inverse)",
              borderRadius: "8px",
              fontSize: "11px",
              fontWeight: 600,
              outline: "none",
            }}
          />
          <Button
            minimal
            small
            text={t("m03.aoi.banner.finish")}
            icon="tick"
            onClick={onFinishModifyPolygon}
            style={{
              background: "var(--accent)",
              color: "var(--text)",
              fontWeight: 700,
              borderRadius: "8px",
              fontSize: "11px",
              flex: 1,
              outline: "none",
            }}
          />
        </div>
      </div>
    );
  }

  return null;
};
