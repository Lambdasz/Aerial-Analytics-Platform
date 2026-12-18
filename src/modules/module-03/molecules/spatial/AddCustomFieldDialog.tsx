import React, { useState } from "react";
import { Button, Dialog } from "@blueprintjs/core";
import type { FieldDef, FieldKind } from "../../types/spatialResult";
import {
  validateCustomFieldKey,
  validateCustomFieldsCount,
  validateFieldLabel,
  validateFieldUnit,
} from "../../lib/fieldValidation";
import { useI18n } from "../../../../lib/i18n";

interface AddCustomFieldDialogProps {
  isOpen: boolean;
  onClose: () => void;
  existingFields: FieldDef[];
  onAddField: (field: FieldDef, initialValue?: unknown) => void;
}

export const AddCustomFieldDialog: React.FC<AddCustomFieldDialogProps> = ({
  isOpen,
  onClose,
  existingFields,
  onAddField,
}) => {
  const { t } = useI18n();
  const [newLabel, setNewLabel] = useState("");
  const [newKey, setNewKey] = useState("");
  const [newUnit, setNewUnit] = useState("");
  const [newKind, setNewKind] = useState<FieldKind>("text");
  const [newInitialVal, setNewInitialVal] = useState("");
  const [addError, setAddError] = useState<string | null>(null);

  // Auto-slugify label to snake_case key
  const handleLabelChange = (val: string) => {
    setNewLabel(val);
    const slug = val
      .toLowerCase()
      .trim()
      .replace(/[^a-z0-9_]+/g, "_")
      .replace(/^_+|_+$/g, "")
      .substring(0, 40);
    setNewKey(slug);
    setAddError(null);
  };

  const handleResetAndClose = () => {
    setNewLabel("");
    setNewKey("");
    setNewUnit("");
    setNewKind("text");
    setNewInitialVal("");
    setAddError(null);
    onClose();
  };

  const handleSave = () => {
    // 1. Validate label
    const labelErr = validateFieldLabel(newLabel);
    if (labelErr) {
      setAddError(labelErr);
      return;
    }

    // 2. Validate key
    const existingKeys = existingFields.map((f) => f.key);
    const keyErr = validateCustomFieldKey(newKey, existingKeys);
    if (keyErr) {
      setAddError(keyErr);
      return;
    }

    // 3. Validate unit
    const unitErr = validateFieldUnit(newUnit);
    if (unitErr) {
      setAddError(unitErr);
      return;
    }

    // 4. Validate custom field quota
    const countErr = validateCustomFieldsCount([
      ...existingFields,
      {
        key: newKey,
        label: newLabel,
        custom: true,
        visible: true,
      },
    ]);
    if (countErr) {
      setAddError(countErr);
      return;
    }

    let parsedInitial: unknown = undefined;
    if (newInitialVal.trim().length > 0) {
      if (newKind === "number") {
        const num = Number(newInitialVal.trim());
        if (!Number.isFinite(num)) {
          setAddError(t("m03.fv.initialNumber"));
          return;
        }
        parsedInitial = num;
      } else if (newKind === "boolean") {
        parsedInitial = newInitialVal.trim().toLowerCase() === "true";
      } else {
        parsedInitial = newInitialVal.trim();
      }
    }

    const created: FieldDef = {
      key: newKey.trim(),
      label: newLabel.trim(),
      unit: newUnit.trim() ? newUnit.trim() : null,
      visible: true,
      custom: true,
      kind: newKind,
    };

    onAddField(created, parsedInitial);
    handleResetAndClose();
  };

  return (
    <Dialog
      isOpen={isOpen}
      onClose={handleResetAndClose}
      title={t("m03.af.title")}
      style={{ width: "420px", borderRadius: "16px" }}
    >
      <div style={{ padding: "16px 20px" }}>
        {addError && (
          <div
            style={{
              background: "var(--danger-tint)",
              color: "var(--danger-text)",
              padding: "8px 12px",
              borderRadius: "8px",
              fontSize: "12px",
              marginBottom: "12px",
            }}
          >
            {addError}
          </div>
        )}

        <div style={{ marginBottom: "12px" }}>
          <div
            style={{
              fontSize: "12px",
              fontWeight: 600,
              color: "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.af.label")}
          </div>
          <input
            id="new-field-label"
            type="text"
            value={newLabel}
            onChange={(e) => handleLabelChange(e.target.value)}
            placeholder={t("m03.af.labelPlaceholder")}
            style={{
              width: "100%",
              padding: "9px 12px",
              fontSize: "13px",
              background: "var(--surface-muted)",
              border: "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
        </div>

        <div style={{ marginBottom: "12px" }}>
          <div
            style={{
              fontSize: "12px",
              fontWeight: 600,
              color: "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.af.key")}
          </div>
          <input
            id="new-field-key"
            type="text"
            value={newKey}
            onChange={(e) => setNewKey(e.target.value.toLowerCase())}
            placeholder="kondisi_daun"
            style={{
              width: "100%",
              padding: "9px 12px",
              fontSize: "13px",
              background: "var(--surface-muted)",
              border: "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "3px" }}>
            {t("m03.af.keyHelp")}
          </div>
        </div>

        <div style={{ display: "flex", gap: "12px", marginBottom: "12px" }}>
          <div style={{ flex: 1 }}>
            <div
              style={{
                fontSize: "12px",
                fontWeight: 600,
                color: "var(--text-muted)",
                marginBottom: "4px",
              }}
            >
              {t("m03.af.dataType")}
            </div>
            <select
              id="new-field-kind"
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as FieldKind)}
              style={{
                width: "100%",
                padding: "9px 12px",
                fontSize: "13px",
                borderRadius: "10px",
                border: "none",
                background: "var(--surface-muted)",
                color: "var(--text)",
                outline: "none",
                boxSizing: "border-box",
                cursor: "pointer",
              }}
            >
              <option value="text">{t("m03.af.kindText")}</option>
              <option value="number">{t("m03.af.kindNumber")}</option>
              <option value="boolean">{t("m03.af.kindBoolean")}</option>
            </select>
          </div>

          <div style={{ flex: 1 }}>
            <div
              style={{
                fontSize: "12px",
                fontWeight: 600,
                color: "var(--text-muted)",
                marginBottom: "4px",
              }}
            >
              {t("m03.af.unit")}
            </div>
            <input
              id="new-field-unit"
              type="text"
              value={newUnit}
              onChange={(e) => setNewUnit(e.target.value)}
              placeholder={t("m03.af.unitPlaceholder")}
              style={{
                width: "100%",
                padding: "9px 12px",
                fontSize: "13px",
                background: "var(--surface-muted)",
                border: "none",
                borderRadius: "10px",
                outline: "none",
                color: "var(--text)",
                boxSizing: "border-box",
              }}
            />
          </div>
        </div>

        <div style={{ marginBottom: "16px" }}>
          <div
            style={{
              fontSize: "12px",
              fontWeight: 600,
              color: "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.af.initial")}
          </div>
          {newKind === "boolean" ? (
            <select
              id="new-field-init"
              value={newInitialVal}
              onChange={(e) => setNewInitialVal(e.target.value)}
              style={{
                width: "100%",
                padding: "9px 12px",
                fontSize: "13px",
                borderRadius: "10px",
                border: "none",
                background: "var(--surface-muted)",
                color: "var(--text)",
                outline: "none",
                boxSizing: "border-box",
                cursor: "pointer",
              }}
            >
              <option value="">{t("m03.af.empty")}</option>
              <option value="true">{t("m03.fve.true")}</option>
              <option value="false">{t("m03.fve.false")}</option>
            </select>
          ) : (
            <input
              id="new-field-init"
              type={newKind === "number" ? "number" : "text"}
              value={newInitialVal}
              onChange={(e) => setNewInitialVal(e.target.value)}
              placeholder={newKind === "number" ? "0" : t("m03.af.defaultPlaceholder")}
              style={{
                width: "100%",
                padding: "9px 12px",
                fontSize: "13px",
                background: "var(--surface-muted)",
                border: "none",
                borderRadius: "10px",
                outline: "none",
                color: "var(--text)",
                boxSizing: "border-box",
              }}
            />
          )}
          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "3px" }}>
            {t("m03.af.initialHelp")}
          </div>
        </div>

        <div
          style={{
            display: "flex",
            justifyContent: "flex-end",
            gap: "8px",
            marginTop: "20px",
          }}
        >
          <Button
            minimal
            text={t("common.cancel")}
            onClick={handleResetAndClose}
            style={{
              borderRadius: "8px",
              background: "var(--surface-chip)",
              color: "var(--text-body)",
              fontWeight: 600,
              padding: "6px 14px",
            }}
          />
          <Button
            minimal
            text={t("m03.fm.addField")}
            onClick={handleSave}
            style={{
              borderRadius: "8px",
              background: "var(--surface-inverse)",
              color: "var(--text-inverse)",
              fontWeight: 600,
              padding: "6px 16px",
            }}
          />
        </div>
      </div>
    </Dialog>
  );
};
