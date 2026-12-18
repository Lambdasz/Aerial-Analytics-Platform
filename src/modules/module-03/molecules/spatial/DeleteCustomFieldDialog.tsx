import React from "react";
import { Button, Dialog } from "@blueprintjs/core";
import type { FieldDef } from "../../types/spatialResult";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

interface DeleteCustomFieldDialogProps {
  field: FieldDef | null;
  onClose: () => void;
  onConfirm: (field: FieldDef) => void;
}

export const DeleteCustomFieldDialog: React.FC<DeleteCustomFieldDialogProps> = ({
  field,
  onClose,
  onConfirm,
}) => {
  const { t } = useI18n();
  return (
    <Dialog
      isOpen={Boolean(field)}
      onClose={onClose}
      title={t("m03.df.title")}
      style={{ width: "420px", borderRadius: "16px" }}
    >
      <div style={{ padding: "16px 20px" }}>
        <p style={{ fontSize: "13px", lineHeight: "1.5" }}>
          <Rich
            text={t("m03.df.confirm")}
            values={{ label: <strong>{field?.label}</strong>, key: <code>{field?.key}</code> }}
          />
        </p>
        <p style={{ fontSize: "12px", color: "var(--text-muted)" }}>{t("m03.df.warning")}</p>
        <div style={{ display: "flex", justifyContent: "flex-end", gap: "8px", marginTop: "16px" }}>
          <Button
            minimal
            text={t("common.cancel")}
            onClick={onClose}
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
            text={t("m03.df.delete")}
            style={{
              borderRadius: "8px",
              background: "var(--danger)",
              color: "var(--text-inverse)",
              fontWeight: 600,
              padding: "6px 16px",
            }}
            onClick={() => {
              if (field) {
                onConfirm(field);
                onClose();
              }
            }}
          />
        </div>
      </div>
    </Dialog>
  );
};
