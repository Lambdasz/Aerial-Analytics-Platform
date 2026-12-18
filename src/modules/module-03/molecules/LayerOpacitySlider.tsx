import React from "react";
import { useI18n } from "../../../lib/i18n";

interface LayerOpacitySliderProps {
  opacity: number;
  isVisible: boolean;
  onChange: (opacity: number) => void;
}

export const LayerOpacitySlider: React.FC<LayerOpacitySliderProps> = ({
  opacity,
  isVisible,
  onChange,
}) => {
  const { t } = useI18n();
  return (
    <div
      style={{
        marginTop: "12px",
        paddingTop: "10px",
        borderTop: "1px solid var(--border)",
        opacity: isVisible ? 1 : 0.55,
        transition: "opacity 0.2s ease",
      }}
    >
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          marginBottom: "6px",
          fontSize: "11px",
          color: "var(--text-muted)",
        }}
      >
        <span style={{ fontWeight: 500 }}>{t("m03.layer.opacity")}</span>
        <span
          style={{
            fontSize: "11px",
            fontWeight: 600,
            color: "var(--text)",
            background: "var(--surface-chip)",
            padding: "2px 6px",
            borderRadius: "6px",
          }}
        >
          {Math.round(opacity * 100)}%
        </span>
      </div>

      <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
        <input
          type="range"
          min="0"
          max="1"
          step="0.05"
          value={opacity}
          onChange={(e) => {
            onChange(parseFloat(e.target.value));
          }}
          style={{
            width: "100%",
            height: "4px",
            borderRadius: "999px",
            background: `linear-gradient(to right, var(--surface-inverse) ${opacity * 100}%, var(--surface-hover) ${opacity * 100}%)`,
            outline: "none",
            cursor: "pointer",
            appearance: "none",
            WebkitAppearance: "none",
            accentColor: "var(--accent)",
          }}
        />
      </div>
    </div>
  );
};
