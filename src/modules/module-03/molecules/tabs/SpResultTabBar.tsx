import React from "react";
import { useI18n } from "../../../../lib/i18n";

type SpResultTabKey = "general" | "fields" | "values";

interface SpResultTabBarProps {
  selectedTab: SpResultTabKey;
  onSelectTab: (tab: SpResultTabKey) => void;
  fieldsCount: number;
}

interface TabItem {
  key: SpResultTabKey;
  label: string;
}

export const SpResultTabBar: React.FC<SpResultTabBarProps> = ({
  selectedTab,
  onSelectTab,
  fieldsCount,
}) => {
  const { t } = useI18n();
  const tabs: TabItem[] = [
    { key: "general", label: t("m03.sp.tab.general") },
    { key: "fields", label: t("m03.sp.tab.fields", { count: fieldsCount }) },
    { key: "values", label: t("m03.sp.tab.values") },
  ];

  return (
    <div
      style={{
        display: "flex",
        background: "var(--surface-chip)",
        padding: "3px",
        borderRadius: "8px",
        gap: "3px",
        marginBottom: "16px",
      }}
    >
      {tabs.map((tab) => {
        const isActive = selectedTab === tab.key;
        return (
          <button
            key={tab.key}
            type="button"
            onClick={() => onSelectTab(tab.key)}
            style={{
              flex: 1,
              padding: "8px 10px",
              fontSize: "12px",
              fontWeight: isActive ? 600 : 500,
              color: isActive ? "var(--text)" : "var(--text-muted)",
              background: isActive ? "var(--surface)" : "transparent",
              border: "none",
              outline: "none",
              borderRadius: "6px",
              boxShadow: isActive ? "0 1px 3px rgba(0,0,0,0.08)" : "none",
              cursor: "pointer",
              transition: "all 0.15s ease",
              whiteSpace: "nowrap",
              userSelect: "none",
            }}
          >
            {tab.label}
          </button>
        );
      })}
    </div>
  );
};
