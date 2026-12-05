import React from "react";
import { useI18n } from "../../../../lib/i18n";

export interface AoiTypeSelectorProps {
  aoiName: string;
  setAoiName: (name: string) => void;
  aoiType: string;
  setAoiType: (type: string) => void;
  disabled?: boolean;
}

export const AoiTypeSelector: React.FC<AoiTypeSelectorProps> = ({
  aoiName,
  setAoiName,
  aoiType,
  setAoiType,
  disabled = false,
}) => {
  const { t } = useI18n();
  return (
    <>
      {/* Input Nama Area */}
      <div style={{ marginBottom: "14px" }}>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "#64748b",
            marginBottom: "6px",
          }}
        >
          {t("m03.aoi.form.name")} <span style={{ color: "#ef4444" }}>*</span>
        </div>
        <input
          value={aoiName}
          onChange={(e) => setAoiName(e.target.value)}
          placeholder={t("m03.aoi.form.namePlaceholder")}
          disabled={disabled}
          style={{
            width: "100%",
            padding: "9px 12px",
            fontSize: "13px",
            borderRadius: "10px",
            border: "none",
            background: "#f8fafc",
            color: "#0f172a",
            outline: "none",
            boxSizing: "border-box",
          }}
        />
      </div>

      {/* Input Tipe Area */}
      <div style={{ marginBottom: "16px" }}>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "#64748b",
            marginBottom: "6px",
          }}
        >
          {t("m03.aoi.form.type")}{" "}
          <span style={{ fontWeight: 400, color: "#94a3b8" }}>{t("m01.optional")}</span>
        </div>
        <input
          value={aoiType}
          onChange={(e) => setAoiType(e.target.value)}
          placeholder={t("m03.aoi.form.typePlaceholder")}
          disabled={disabled}
          style={{
            width: "100%",
            padding: "9px 12px",
            fontSize: "13px",
            borderRadius: "10px",
            border: "none",
            background: "#f8fafc",
            color: "#0f172a",
            outline: "none",
            boxSizing: "border-box",
          }}
        />
      </div>
    </>
  );
};
