import React from "react";
import { useI18n } from "../../../lib/i18n";
import { formatCategoryLabel } from "../lib/layerCategory";

interface LayerCategoryFilterProps {
  categories: string[];
  selectedCategory: string;
  onSelectCategory: (category: string) => void;
}

export const LayerCategoryFilter: React.FC<LayerCategoryFilterProps> = ({
  categories,
  selectedCategory,
  onSelectCategory,
}) => {
  const { t } = useI18n();
  return (
    <div
      style={{
        display: "flex",
        gap: "3px",
        background: "var(--surface-chip)",
        padding: "3px",
        borderRadius: "8px",
        marginBottom: "12px",
      }}
    >
      {categories.map((category) => {
        const isActive = selectedCategory === category;
        const label = formatCategoryLabel(category, t);
        return (
          <button
            key={category}
            type="button"
            onClick={() => onSelectCategory(category)}
            style={{
              flex: 1,
              textAlign: "center",
              padding: "5px 4px",
              borderRadius: "6px",
              fontSize: "11px",
              fontWeight: isActive ? 600 : 500,
              cursor: "pointer",
              border: "none",
              outline: "none",
              background: isActive ? "var(--surface)" : "transparent",
              color: isActive ? "var(--text)" : "var(--text-muted)",
              boxShadow: isActive ? "0 1px 3px rgba(0, 0, 0, 0.08)" : "none",
              transition: "all 0.15s ease",
              whiteSpace: "nowrap",
              userSelect: "none",
            }}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
};
