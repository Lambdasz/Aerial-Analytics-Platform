import React from "react";
import { GeomTypePill } from "../../atoms/GeomTypePill";
import type { AnnotationGeomType } from "../../types/layer";
import { useI18n, type MessageKey } from "../../../../lib/i18n";

interface AnnotationShapeSelectorProps {
  geomType: AnnotationGeomType;
  onChange: (type: AnnotationGeomType) => void;
  disabled?: boolean;
}

const SHAPE_OPTIONS: ReadonlyArray<{
  id: AnnotationGeomType;
  label: MessageKey;
}> = [
  { id: "Point", label: "m03.geom.point" },
  { id: "LineString", label: "m03.geom.line" },
  { id: "Polygon", label: "m03.geom.polygon" },
];

export const AnnotationShapeSelector: React.FC<AnnotationShapeSelectorProps> = ({
  geomType,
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
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
        }}
      >
        <span>{t("m03.ann.shape")}</span>
        <GeomTypePill geomType={geomType} translateLabel />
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
        {SHAPE_OPTIONS.map((item) => {
          const isActive = geomType === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onChange(item.id)}
              disabled={disabled}
              style={{
                flex: 1,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                padding: "5px 4px",
                borderRadius: "6px",
                border: "none",
                outline: "none",
                background: isActive ? "var(--surface)" : "transparent",
                boxShadow: isActive ? "0 1px 3px rgba(0, 0, 0, 0.08)" : "none",
                color: isActive ? "var(--text)" : "var(--text-muted)",
                fontWeight: isActive ? 600 : 500,
                fontSize: "11px",
                cursor: disabled ? "not-allowed" : "pointer",
                transition: "all 0.15s ease",
                userSelect: "none",
              }}
            >
              {t(item.label)}
            </button>
          );
        })}
      </div>
    </div>
  );
};
