import React from "react";
import { Button, Icon } from "@blueprintjs/core";
import type { AnnotationGeomType } from "./AnnotationForm";
import { useI18n } from "../../../lib/i18n";

interface AnnotationInteractiveBannerProps {
  pickingGeomType: AnnotationGeomType;
  onCancel?: () => void;
  onFinish?: () => void;
}

export const AnnotationInteractiveBanner: React.FC<AnnotationInteractiveBannerProps> = ({
  pickingGeomType,
  onCancel,
  onFinish,
}) => {
  const { t } = useI18n();
  const handleCancel = () => {
    if (onCancel) {
      onCancel();
    } else {
      window.dispatchEvent(new CustomEvent("annotation:cancel-picking"));
    }
  };

  const handleFinish = () => {
    if (onFinish) {
      onFinish();
    } else {
      window.dispatchEvent(new CustomEvent("annotation:finish-picking"));
    }
  };

  return (
    <div
      style={{
        background: "var(--surface-inverse)",
        borderRadius: "12px",
        padding: "12px 14px",
        color: "var(--text-inverse)",
        boxShadow: "0 4px 12px rgba(15, 23, 42, 0.25)",
        display: "flex",
        flexDirection: "column",
        gap: "8px",
        marginBottom: "14px",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
        <Icon icon="locate" color="var(--accent-text)" size={16} />
        <span style={{ fontSize: "12px", fontWeight: 600 }}>{t("m03.ann.banner.title")}</span>
      </div>
      <p style={{ fontSize: "11px", color: "var(--text-subtle)", margin: 0, lineHeight: 1.4 }}>
        {pickingGeomType === "Point"
          ? t("m03.ann.banner.point")
          : pickingGeomType === "LineString"
            ? t("m03.ann.banner.line")
            : t("m03.ann.banner.polygon")}
      </p>
      <div style={{ display: "flex", gap: "6px", marginTop: "2px" }}>
        <Button
          small
          text={t("common.cancel")}
          onClick={handleCancel}
          style={{
            flex: 1,
            background: "var(--surface-inverse)",
            color: "var(--text-inverse)",
            border: "none",
            borderRadius: "6px",
            fontSize: "11px",
          }}
        />
        <Button
          small
          text={t("m03.aoi.banner.finish")}
          onClick={handleFinish}
          style={{
            flex: 1,
            background: "var(--accent)",
            color: "var(--text)",
            border: "none",
            fontWeight: 600,
            borderRadius: "6px",
            fontSize: "11px",
          }}
        />
      </div>
    </div>
  );
};
