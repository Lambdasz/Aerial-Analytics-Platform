import React, { useState } from "react";
import { Button } from "@blueprintjs/core";
import type { FieldDef } from "../types/spatialResult";
import { FieldSchemaRow } from "./spatial/FieldSchemaRow";
import { AddCustomFieldDialog } from "./spatial/AddCustomFieldDialog";
import { DeleteCustomFieldDialog } from "./spatial/DeleteCustomFieldDialog";
import { useI18n, type MessageKey } from "../../../lib/i18n";

interface FieldManagerTableProps {
  fields: FieldDef[];
  onChange: (fields: FieldDef[]) => void;
  onDeleteCustomField: (field: FieldDef) => void;
  onAddField: (field: FieldDef, initialValue?: unknown) => void;
}

const TABLE_HEADERS: ReadonlyArray<{
  label: MessageKey;
  width: string | undefined;
  align: "center" | "left";
}> = [
  { label: "m03.fm.order", width: "52px", align: "center" },
  { label: "m03.fm.show", width: "40px", align: "center" },
  { label: "m03.fm.label", width: undefined, align: "left" },
  { label: "m03.fm.unit", width: "80px", align: "left" },
  { label: "m03.fm.type", width: "70px", align: "center" },
  { label: "m01.picker.actions", width: "40px", align: "center" },
];

export const FieldManagerTable: React.FC<FieldManagerTableProps> = ({
  fields,
  onChange,
  onDeleteCustomField,
  onAddField,
}) => {
  const { t } = useI18n();
  const [isAddOpen, setIsAddOpen] = useState(false);
  const [confirmDeleteField, setConfirmDeleteField] = useState<FieldDef | null>(null);

  const moveField = (index: number, direction: -1 | 1) => {
    const target = index + direction;
    if (target < 0 || target >= fields.length) return;
    const copy = [...fields];
    const temp = copy[index];
    copy[index] = copy[target];
    copy[target] = temp;
    onChange(copy);
  };

  const toggleVisible = (index: number) => {
    const copy = [...fields];
    copy[index] = { ...copy[index], visible: !copy[index].visible };
    onChange(copy);
  };

  const updateLabel = (index: number, label: string) => {
    const copy = [...fields];
    copy[index] = { ...copy[index], label };
    onChange(copy);
  };

  const updateUnit = (index: number, unit: string) => {
    const copy = [...fields];
    copy[index] = { ...copy[index], unit: unit ? unit : null };
    onChange(copy);
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          marginBottom: "2px",
        }}
      >
        <div>
          <span style={{ fontWeight: 600, fontSize: "13px", color: "var(--text)" }}>
            {t("m03.fm.title")}
          </span>
          <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>{t("m03.fm.subtitle")}</div>
        </div>
        <Button
          icon="plus"
          minimal
          small
          text={t("m03.fm.addField")}
          onClick={() => setIsAddOpen(true)}
          style={{
            background: "var(--surface-inverse)",
            color: "var(--text-inverse)",
            borderRadius: "8px",
            padding: "5px 12px",
            fontSize: "11px",
            fontWeight: 600,
          }}
        />
      </div>

      <div style={{ maxHeight: "260px", overflowY: "auto", borderRadius: "10px" }}>
        <table style={{ width: "100%", fontSize: "12px", borderCollapse: "collapse" }}>
          <thead>
            <tr style={{ background: "var(--surface-muted)" }}>
              {TABLE_HEADERS.map((th) => (
                <th
                  key={th.label}
                  style={{
                    width: th.width,
                    textAlign: th.align,
                    padding: "8px 6px",
                    color: "var(--text-muted)",
                    fontSize: "11px",
                    fontWeight: 600,
                  }}
                >
                  {t(th.label)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {fields.map((f, idx) => (
              <FieldSchemaRow
                key={f.key}
                field={f}
                index={idx}
                isFirst={idx === 0}
                isLast={idx === fields.length - 1}
                onMove={moveField}
                onToggleVisible={toggleVisible}
                onUpdateLabel={updateLabel}
                onUpdateUnit={updateUnit}
                onRequestDelete={(fieldToDelete) => setConfirmDeleteField(fieldToDelete)}
              />
            ))}
          </tbody>
        </table>
      </div>

      <AddCustomFieldDialog
        isOpen={isAddOpen}
        onClose={() => setIsAddOpen(false)}
        existingFields={fields}
        onAddField={onAddField}
      />
      <DeleteCustomFieldDialog
        field={confirmDeleteField}
        onClose={() => setConfirmDeleteField(null)}
        onConfirm={onDeleteCustomField}
      />
    </div>
  );
};
