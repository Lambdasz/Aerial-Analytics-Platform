import React, { useMemo, useState } from "react";
import { Button, Tooltip } from "@blueprintjs/core";
import type { SpatialResult } from "../types/map";
import type { FieldDef } from "../types/spatialResult";
import { formatFieldValue, getFeatureDisplayName } from "../lib/fieldResolution";
import { useI18n } from "../../../lib/i18n";

interface SpResultFeaturesTableProps {
  features: SpatialResult[];
  fields: FieldDef[];
  selectedIndex: number;
  onSelectIndex: (index: number) => void;
  onFocusFeature?: (feature: SpatialResult) => void;
}

export const SpResultFeaturesTable: React.FC<SpResultFeaturesTableProps> = ({
  features,
  fields,
  selectedIndex,
  onSelectIndex,
  onFocusFeature,
}) => {
  const { t } = useI18n();
  const [viewMode, setViewMode] = useState<"single" | "table">("single");

  const safeIndex =
    features.length === 0 ? 0 : Math.min(Math.max(selectedIndex, 0), features.length - 1);
  const activeFeature = features[safeIndex] ?? null;
  const activeMode = features.length > 1 ? viewMode : "single";

  const editedFieldSet = useMemo(
    () => new Set(activeFeature?.edited_fields ?? []),
    [activeFeature],
  );

  if (features.length === 0) {
    return null;
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
      {/* Mode switcher & feature navigation when features > 1 */}
      {features.length > 1 && (
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "8px",
          }}
        >
          <div
            style={{
              display: "inline-flex",
              background: "var(--surface-chip)",
              padding: "3px",
              borderRadius: "8px",
              gap: "2px",
            }}
          >
            <button
              type="button"
              onClick={() => setViewMode("single")}
              style={{
                border: "none",
                borderRadius: "6px",
                padding: "4px 10px",
                fontSize: "12px",
                fontWeight: activeMode === "single" ? 600 : 500,
                color: activeMode === "single" ? "var(--text)" : "var(--text-muted)",
                background: activeMode === "single" ? "var(--surface)" : "transparent",
                boxShadow: activeMode === "single" ? "0 1px 2px rgba(0, 0, 0, 0.08)" : "none",
                cursor: "pointer",
              }}
            >
              {t("m03.sp.detail.modeSingle")}
            </button>
            <button
              type="button"
              onClick={() => setViewMode("table")}
              style={{
                border: "none",
                borderRadius: "6px",
                padding: "4px 10px",
                fontSize: "12px",
                fontWeight: activeMode === "table" ? 600 : 500,
                color: activeMode === "table" ? "var(--text)" : "var(--text-muted)",
                background: activeMode === "table" ? "var(--surface)" : "transparent",
                boxShadow: activeMode === "table" ? "0 1px 2px rgba(0, 0, 0, 0.08)" : "none",
                cursor: "pointer",
              }}
            >
              {t("m03.sp.detail.modeTable", { count: features.length })}
            </button>
          </div>

          {activeMode === "single" && (
            <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
              <Button
                icon="chevron-left"
                minimal
                small
                disabled={safeIndex <= 0}
                title={t("m03.sp.detail.prevFeature")}
                onClick={() => onSelectIndex(safeIndex - 1)}
              />
              <span style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-body)" }}>
                {t("m03.sp.featureOf", { n: safeIndex + 1, total: features.length })}
              </span>
              <Button
                icon="chevron-right"
                minimal
                small
                disabled={safeIndex >= features.length - 1}
                title={t("m03.sp.detail.nextFeature")}
                onClick={() => onSelectIndex(safeIndex + 1)}
              />
            </div>
          )}
        </div>
      )}

      {activeMode === "single" && activeFeature ? (
        <div
          style={{
            border: "1px solid var(--border)",
            borderRadius: "12px",
            overflow: "hidden",
            background: "var(--surface)",
          }}
        >
          {/* Active feature sub-header */}
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "8px",
              padding: "10px 14px",
              background: "var(--surface-muted)",
              borderBottom: "1px solid var(--border)",
            }}
          >
            <div style={{ minWidth: 0 }}>
              <div
                style={{
                  fontSize: "13px",
                  fontWeight: 600,
                  color: "var(--text)",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
              >
                {getFeatureDisplayName(activeFeature, safeIndex)}
              </div>
              {activeFeature.source && (
                <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "1px" }}>
                  {t("m03.sp.detail.source")}: {activeFeature.source}
                </div>
              )}
            </div>

            {onFocusFeature && (
              <Button
                icon="locate"
                small
                minimal
                text={t("m03.sp.detail.focusFeature")}
                onClick={() => onFocusFeature(activeFeature)}
                style={{ fontSize: "11px", fontWeight: 600, flexShrink: 0 }}
              />
            )}
          </div>

          {/* Feature attribute key-value table */}
          {fields.length === 0 ? (
            <div
              style={{
                padding: "16px",
                textAlign: "center",
                fontSize: "12px",
                color: "var(--text-subtle)",
                fontStyle: "italic",
              }}
            >
              {t("m03.pop.noFields")}
            </div>
          ) : (
            <table style={{ width: "100%", borderCollapse: "collapse", fontSize: "12px" }}>
              <thead>
                <tr
                  style={{ borderBottom: "1px solid var(--border)", background: "var(--surface)" }}
                >
                  <th
                    style={{
                      textAlign: "left",
                      padding: "8px 14px",
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--text-muted)",
                      textTransform: "uppercase",
                      letterSpacing: "0.4px",
                    }}
                  >
                    {t("m03.sp.detail.colField")}
                  </th>
                  <th
                    style={{
                      textAlign: "right",
                      padding: "8px 14px",
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--text-muted)",
                      textTransform: "uppercase",
                      letterSpacing: "0.4px",
                    }}
                  >
                    {t("m03.sp.detail.colValue")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {fields.map((field, idx) => {
                  const rawVal = activeFeature.properties?.[field.key];
                  const formatted = formatFieldValue(rawVal, field.unit, field.kind);
                  const isEdited = editedFieldSet.has(field.key);
                  const isHidden = field.visible === false;

                  return (
                    <tr
                      key={field.key}
                      style={{
                        borderBottom:
                          idx === fields.length - 1 ? "none" : "1px solid var(--border)",
                        opacity: isHidden ? 0.72 : 1,
                      }}
                    >
                      <td style={{ padding: "8px 14px", verticalAlign: "top" }}>
                        <div
                          style={{
                            display: "flex",
                            alignItems: "center",
                            gap: "6px",
                            flexWrap: "wrap",
                          }}
                        >
                          <span style={{ fontWeight: 600, color: "var(--text)" }}>
                            {field.label}
                          </span>
                          {field.custom && (
                            <span
                              style={{
                                fontSize: "10px",
                                fontWeight: 600,
                                color: "var(--accent-text)",
                                background: "var(--accent-tint)",
                                padding: "1px 5px",
                                borderRadius: "4px",
                              }}
                            >
                              {t("m03.sp.detail.badgeCustom")}
                            </span>
                          )}
                          {isEdited && (
                            <span
                              style={{
                                fontSize: "10px",
                                fontWeight: 600,
                                color: "var(--warning-text)",
                                background: "var(--warning-tint)",
                                padding: "1px 5px",
                                borderRadius: "4px",
                              }}
                            >
                              {t("m03.sp.detail.badgeEdited")}
                            </span>
                          )}
                          {isHidden && (
                            <span
                              style={{
                                fontSize: "10px",
                                fontWeight: 600,
                                color: "var(--text-body)",
                                background: "var(--surface-hover)",
                                padding: "1px 5px",
                                borderRadius: "4px",
                              }}
                            >
                              {t("m03.sp.detail.badgeHidden")}
                            </span>
                          )}
                        </div>
                        <div
                          style={{
                            fontSize: "10px",
                            fontFamily: "monospace",
                            color: "var(--text-subtle)",
                            marginTop: "2px",
                          }}
                        >
                          {field.key}
                        </div>
                      </td>
                      <td
                        style={{
                          padding: "8px 14px",
                          textAlign: "right",
                          fontWeight: 600,
                          color: "var(--text)",
                          verticalAlign: "middle",
                          wordBreak: "break-word",
                        }}
                      >
                        {formatted}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      ) : (
        /* All Features Table Mode (scrollable) */
        <div
          style={{
            border: "1px solid var(--border)",
            borderRadius: "12px",
            overflow: "auto",
            maxHeight: "300px",
            background: "var(--surface)",
          }}
        >
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: "12px" }}>
            <thead
              style={{ position: "sticky", top: 0, zIndex: 1, background: "var(--surface-muted)" }}
            >
              <tr style={{ borderBottom: "1px solid var(--border)" }}>
                <th
                  style={{
                    textAlign: "left",
                    padding: "8px 10px",
                    fontSize: "11px",
                    fontWeight: 600,
                    color: "var(--text-muted)",
                    whiteSpace: "nowrap",
                  }}
                >
                  {t("m03.sp.detail.colIndex")}
                </th>
                <th
                  style={{
                    textAlign: "left",
                    padding: "8px 10px",
                    fontSize: "11px",
                    fontWeight: 600,
                    color: "var(--text-muted)",
                    whiteSpace: "nowrap",
                  }}
                >
                  {t("m03.sp.detail.colFeature")}
                </th>
                {fields.map((field) => (
                  <th
                    key={field.key}
                    style={{
                      textAlign: "right",
                      padding: "8px 10px",
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--text-muted)",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {field.label}
                  </th>
                ))}
                {onFocusFeature && (
                  <th
                    style={{
                      textAlign: "center",
                      padding: "8px 10px",
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--text-muted)",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {t("m03.sp.detail.colAction")}
                  </th>
                )}
              </tr>
            </thead>
            <tbody>
              {features.map((feat, idx) => {
                const isSelected = idx === safeIndex;
                return (
                  <tr
                    key={`${feat.source}-${idx}`}
                    onClick={() => {
                      onSelectIndex(idx);
                      setViewMode("single");
                    }}
                    style={{
                      borderBottom:
                        idx === features.length - 1 ? "none" : "1px solid var(--border)",
                      background: isSelected ? "var(--accent-tint)" : "var(--surface)",
                      cursor: "pointer",
                    }}
                  >
                    <td
                      style={{ padding: "8px 10px", color: "var(--text-muted)", fontWeight: 500 }}
                    >
                      {idx + 1}
                    </td>
                    <td
                      style={{
                        padding: "8px 10px",
                        fontWeight: 600,
                        color: "var(--text)",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {getFeatureDisplayName(feat, idx)}
                    </td>
                    {fields.map((field) => (
                      <td
                        key={field.key}
                        style={{
                          padding: "8px 10px",
                          textAlign: "right",
                          color: "var(--text)",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {formatFieldValue(feat.properties?.[field.key], field.unit, field.kind)}
                      </td>
                    ))}
                    {onFocusFeature && (
                      <td
                        style={{ padding: "6px 10px", textAlign: "center" }}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <Tooltip content={t("m03.sp.detail.focusFeature")}>
                          <Button
                            icon="locate"
                            minimal
                            small
                            onClick={() => onFocusFeature(feat)}
                          />
                        </Tooltip>
                      </td>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
};
