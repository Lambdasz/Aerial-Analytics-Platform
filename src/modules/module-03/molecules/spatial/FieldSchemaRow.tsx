import React from "react";
import { Button, ButtonGroup, Tooltip } from "@blueprintjs/core";
import type { FieldDef } from "../../types/spatialResult";
import { validateFieldLabel } from "../../lib/fieldValidation";
import { useI18n } from "../../../../lib/i18n";

interface FieldSchemaRowProps {
  field: FieldDef;
  index: number;
  isFirst: boolean;
  isLast: boolean;
  onMove: (index: number, direction: -1 | 1) => void;
  onToggleVisible: (index: number) => void;
  onUpdateLabel: (index: number, label: string) => void;
  onUpdateUnit: (index: number, unit: string) => void;
  onRequestDelete: (field: FieldDef) => void;
}

export const FieldSchemaRow: React.FC<FieldSchemaRowProps> = ({
  field,
  index,
  isFirst,
  isLast,
  onMove,
  onToggleVisible,
  onUpdateLabel,
  onUpdateUnit,
  onRequestDelete,
}) => {
  const { t } = useI18n();
  const isCustom = Boolean(field.custom);
  const labelErr = validateFieldLabel(field.label);

  return (
    <tr
      style={{
        backgroundColor: field.visible ? "inherit" : "var(--surface)",
        opacity: field.visible ? 1 : 0.65,
        borderBottom: "1px solid var(--border)",
      }}
    >
      {/* Order */}
      <td style={{ textAlign: "center", padding: "6px 4px" }}>
        <ButtonGroup minimal>
          <Button icon="chevron-up" small disabled={isFirst} onClick={() => onMove(index, -1)} />
          <Button icon="chevron-down" small disabled={isLast} onClick={() => onMove(index, 1)} />
        </ButtonGroup>
      </td>

      {/* Visibility Toggle */}
      <td style={{ textAlign: "center", padding: "6px 4px" }}>
        <Button
          icon={field.visible ? "eye-open" : "eye-off"}
          minimal
          small
          style={{ color: field.visible ? "var(--text)" : "var(--text-subtle)" }}
          onClick={() => onToggleVisible(index)}
          title={field.visible ? t("m03.fs.hide") : t("m03.fs.show")}
        />
      </td>

      {/* Inline Label */}
      <td style={{ padding: "6px 4px" }}>
        <input
          type="text"
          value={field.label}
          onChange={(e) => onUpdateLabel(index, e.target.value)}
          placeholder={t("m03.fs.labelPlaceholder")}
          style={{
            width: "100%",
            padding: "6px 10px",
            fontSize: "12px",
            background: "var(--surface-muted)",
            border: labelErr ? "1px solid var(--danger)" : "none",
            borderRadius: "8px",
            color: "var(--text)",
            outline: "none",
            boxSizing: "border-box",
          }}
        />
        <div style={{ fontSize: "10px", color: "var(--text-subtle)", marginTop: "2px" }}>
          Key: <code>{field.key}</code>
        </div>
      </td>

      {/* Inline Unit */}
      <td style={{ padding: "6px 4px" }}>
        <input
          type="text"
          value={field.unit || ""}
          onChange={(e) => onUpdateUnit(index, e.target.value)}
          placeholder="m, m²"
          style={{
            width: "100%",
            padding: "6px 8px",
            fontSize: "12px",
            background: "var(--surface-muted)",
            border: "none",
            borderRadius: "8px",
            color: "var(--text)",
            outline: "none",
            boxSizing: "border-box",
          }}
        />
      </td>

      {/* Kind */}
      <td style={{ textAlign: "center", padding: "6px 4px" }}>
        <span
          style={{
            display: "inline-block",
            padding: "2px 8px",
            borderRadius: "6px",
            fontSize: "10px",
            fontWeight: 600,
            background: "var(--surface-chip)",
            color: "var(--text-body)",
          }}
        >
          {field.kind === "number"
            ? t("m03.fs.number")
            : field.kind === "boolean"
              ? t("m03.fs.bool")
              : t("m03.af.kindText")}
        </span>
      </td>

      {/* Delete Action */}
      <td style={{ textAlign: "center", padding: "6px 4px" }}>
        {isCustom ? (
          <Button
            icon="trash"
            minimal
            small
            style={{ color: "var(--text-muted)" }}
            title={t("m03.fs.delete")}
            onClick={() => onRequestDelete(field)}
          />
        ) : (
          <Tooltip content={t("m03.fs.builtin")}>
            <Button icon="trash" minimal small disabled style={{ opacity: 0.3 }} />
          </Tooltip>
        )}
      </td>
    </tr>
  );
};
