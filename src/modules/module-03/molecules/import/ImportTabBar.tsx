import React from "react";
import { useI18n } from "../../../../lib/i18n";

interface ImportTabBarProps {
  activeTab: "A" | "B";
  onTabChange: (tab: "A" | "B") => void;
  disabled?: boolean;
}

export const ImportTabBar: React.FC<ImportTabBarProps> = ({
  activeTab,
  onTabChange,
  disabled = false,
}) => {
  const { t } = useI18n();
  return (
    <div
      style={{
        display: "flex",
        background: "var(--surface-chip)",
        padding: "3px",
        borderRadius: "10px",
        gap: "3px",
        marginBottom: "16px",
      }}
    >
      <button
        type="button"
        disabled={disabled}
        onClick={() => onTabChange("A")}
        style={{
          flex: 1,
          padding: "8px 12px",
          fontSize: "12px",
          fontWeight: activeTab === "A" ? 600 : 500,
          color: activeTab === "A" ? "var(--text)" : "var(--text-muted)",
          background: activeTab === "A" ? "var(--surface)" : "transparent",
          border: "none",
          borderRadius: "8px",
          boxShadow: activeTab === "A" ? "0 1px 3px rgba(0,0,0,0.08)" : "none",
          cursor: disabled ? "not-allowed" : "pointer",
          transition: "all 0.15s ease",
          outline: "none",
        }}
      >
        {t("m03.imp.tabA")}
      </button>
      <button
        type="button"
        disabled={disabled}
        onClick={() => onTabChange("B")}
        style={{
          flex: 1,
          padding: "8px 12px",
          fontSize: "12px",
          fontWeight: activeTab === "B" ? 600 : 500,
          color: activeTab === "B" ? "var(--text)" : "var(--text-muted)",
          background: activeTab === "B" ? "var(--surface)" : "transparent",
          border: "none",
          borderRadius: "8px",
          boxShadow: activeTab === "B" ? "0 1px 3px rgba(0,0,0,0.08)" : "none",
          cursor: disabled ? "not-allowed" : "pointer",
          transition: "all 0.15s ease",
          outline: "none",
        }}
      >
        {t("m03.imp.tabB")}
      </button>
    </div>
  );
};
