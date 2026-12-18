import React from "react";
import { Icon } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";

export type CoordMode = "map" | "manual";

interface AnnotationCoordModeSelectorProps {
  coordMode: CoordMode;
  onChange: (mode: CoordMode) => void;
  disabled?: boolean;
}

export const AnnotationCoordModeSelector: React.FC<AnnotationCoordModeSelectorProps> = ({
  coordMode,
  onChange,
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
        {t("m03.ann.coordMode")}
      </div>

      <div
        style={{
          display: "flex",
          gap: "3px",
          background: "var(--surface-chip)",
          padding: "3px",
          borderRadius: "8px",
        }}
      >
        <button
          type="button"
          onClick={() => onChange("map")}
          disabled={disabled}
          style={{
            flex: 1,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: "6px",
            padding: "5px 4px",
            borderRadius: "6px",
            border: "none",
            outline: "none",
            background: coordMode === "map" ? "var(--surface)" : "transparent",
            boxShadow: coordMode === "map" ? "0 1px 3px rgba(0, 0, 0, 0.08)" : "none",
            color: coordMode === "map" ? "var(--text)" : "var(--text-muted)",
            fontWeight: coordMode === "map" ? 600 : 500,
            fontSize: "11px",
            cursor: disabled ? "not-allowed" : "pointer",
            transition: "all 0.15s ease",
            userSelect: "none",
          }}
        >
          <Icon
            icon="locate"
            size={13}
            color={coordMode === "map" ? "var(--text)" : "var(--text-muted)"}
          />
          {t("m03.ann.drawOnMap")}
        </button>

        <button
          type="button"
          onClick={() => onChange("manual")}
          disabled={disabled}
          style={{
            flex: 1,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: "6px",
            padding: "5px 4px",
            borderRadius: "6px",
            border: "none",
            outline: "none",
            background: coordMode === "manual" ? "var(--surface)" : "transparent",
            boxShadow: coordMode === "manual" ? "0 1px 3px rgba(0, 0, 0, 0.08)" : "none",
            color: coordMode === "manual" ? "var(--text)" : "var(--text-muted)",
            fontWeight: coordMode === "manual" ? 600 : 500,
            fontSize: "11px",
            cursor: disabled ? "not-allowed" : "pointer",
            transition: "all 0.15s ease",
            userSelect: "none",
          }}
        >
          <Icon
            icon="edit"
            size={13}
            color={coordMode === "manual" ? "var(--text)" : "var(--text-muted)"}
          />
          {t("m03.ann.manualInput")}
        </button>
      </div>
    </div>
  );
};
