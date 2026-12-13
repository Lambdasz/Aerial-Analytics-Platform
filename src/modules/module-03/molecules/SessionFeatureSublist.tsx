import React, { useMemo, useState } from "react";
import { Button, InputGroup, Tooltip } from "@blueprintjs/core";
import { useI18n } from "../../../lib/i18n";

export interface SessionFeatureSublistItem {
  id: string;
  label: string;
  badge?: string;
}

export interface SessionFeatureSublistProps {
  items: ReadonlyArray<SessionFeatureSublistItem>;
  hiddenIds?: ReadonlySet<string>;
  onToggleHidden?: (id: string) => void;
  accentColor?: string;
}

/**
 * Sublist of individual items (AOIs or Annotations) inside a per-session layer card
 * when the card is maximized, with per-item visibility toggles (zero `for` loops).
 */
export const SessionFeatureSublist: React.FC<SessionFeatureSublistProps> = ({
  items,
  hiddenIds,
  onToggleHidden,
  accentColor = "var(--color-apple-blue, #007aff)",
}) => {
  const { t } = useI18n();
  const [query, setQuery] = useState("");

  const hiddenCount = useMemo(
    () => items.filter((item) => hiddenIds?.has(item.id)).length,
    [items, hiddenIds],
  );

  const filteredItems = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) return items;
    return items.filter(
      (item) =>
        item.label.toLowerCase().includes(trimmed) ||
        (item.badge?.toLowerCase().includes(trimmed) ?? false),
    );
  }, [items, query]);

  return (
    <div
      style={{
        marginTop: "12px",
        paddingTop: "10px",
        borderTop: "1px solid rgba(15, 23, 42, 0.08)",
      }}
    >
      {items.length > 4 && (
        <InputGroup
          small
          fill
          leftIcon="search"
          placeholder={t("m03.raster.filterPlaceholder")}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          style={{ marginBottom: "8px" }}
        />
      )}

      {hiddenCount > 0 && (
        <Button
          minimal
          small
          text={t("m03.raster.showAll")}
          onClick={() => {
            items
              .filter((item) => hiddenIds?.has(item.id))
              .forEach((item) => onToggleHidden?.(item.id));
          }}
          style={{ marginBottom: "6px", paddingLeft: 0 }}
        />
      )}

      <div style={{ maxHeight: "220px", overflowY: "auto" }}>
        {filteredItems.length === 0 ? (
          <div style={{ fontSize: "11px", color: "var(--color-slate, #64748b)" }}>
            {t("m03.raster.noMatch")}
          </div>
        ) : (
          filteredItems.map((item) => {
            const isHidden = hiddenIds?.has(item.id) ?? false;
            return (
              <div
                key={item.id}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: "8px",
                  padding: "4px 0",
                  borderBottom: "1px solid var(--color-hairline-silver, rgba(15, 23, 42, 0.06))",
                }}
              >
                <span
                  title={item.label}
                  style={{
                    flex: 1,
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    fontSize: "11.5px",
                    color: isHidden ? "var(--color-slate, #94a3b8)" : "var(--color-ink, #0f172a)",
                  }}
                >
                  {item.label}
                </span>
                {item.badge && (
                  <span
                    style={{
                      fontSize: "10px",
                      color: "#64748b",
                      background: "rgba(15, 23, 42, 0.05)",
                      padding: "1px 6px",
                      borderRadius: "999px",
                      flexShrink: 0,
                    }}
                  >
                    {item.badge}
                  </span>
                )}
                <Tooltip
                  content={isHidden ? t("m03.layer.showItem") : t("m03.layer.hideItem")}
                  placement="top"
                >
                  <Button
                    minimal
                    small
                    icon={isHidden ? "eye-off" : "eye-open"}
                    style={{
                      color: isHidden ? "var(--color-slate, #94a3b8)" : accentColor,
                    }}
                    onClick={() => onToggleHidden?.(item.id)}
                  />
                </Tooltip>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
