import React from "react";
import { Dialog, Button } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";

export interface UnsavedChangesDialogProps {
  isOpen: boolean;
  onCancel: () => void;
  onConfirmDiscard: () => void;
}

export const UnsavedChangesDialog: React.FC<UnsavedChangesDialogProps> = ({
  isOpen,
  onCancel,
  onConfirmDiscard,
}) => {
  const { t } = useI18n();
  return (
    <Dialog
      isOpen={isOpen}
      onClose={onCancel}
      title={t("m03.uc.title")}
      style={{ width: "380px", borderRadius: "16px" }}
    >
      <div style={{ padding: "16px 20px" }}>
        <p style={{ fontSize: "13px", lineHeight: "1.5" }}>{t("m03.uc.body")}</p>
        <div
          style={{
            display: "flex",
            justifyContent: "flex-end",
            gap: "8px",
            marginTop: "16px",
          }}
        >
          <Button
            text={t("m03.uc.keepEditing")}
            minimal
            style={{
              borderRadius: "8px",
              background: "#f1f5f9",
              color: "#475569",
              fontWeight: 600,
            }}
            onClick={onCancel}
          />
          <Button
            text={t("m03.uc.discard")}
            minimal
            style={{
              borderRadius: "8px",
              background: "#ef4444",
              color: "#ffffff",
              fontWeight: 600,
            }}
            onClick={onConfirmDiscard}
          />
        </div>
      </div>
    </Dialog>
  );
};
