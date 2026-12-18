import React from "react";
import { useI18n } from "../../../lib/i18n";

interface GeomTypePillProps {
  geomType: string;
  translateLabel?: boolean;
}

export const GeomTypePill: React.FC<GeomTypePillProps> = ({ geomType, translateLabel = false }) => {
  const { t } = useI18n();
  let label = geomType;
  if (translateLabel) {
    if (geomType === "Point") {
      label = t("m03.geom.point");
    } else if (geomType === "Line" || geomType === "LineString") {
      label = t("m03.geom.line");
    } else if (geomType === "Polygon") {
      label = t("m03.geom.polygon");
    }
  }

  return (
    <span
      style={{
        background: "var(--surface-hover)",
        color: "var(--text-body)",
        padding: "2px 8px",
        borderRadius: "6px",
        fontSize: "10px",
        fontWeight: 600,
      }}
    >
      {label}
    </span>
  );
};
