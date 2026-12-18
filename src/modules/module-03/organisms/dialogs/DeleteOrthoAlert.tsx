import React from "react";
import { Dialog, Button, Spinner, Classes } from "@blueprintjs/core";
import type { DeleteOrthoSummary, StoredImageMetadata } from "../../types/storage";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

interface DeleteOrthoAlertProps {
  isOpen: boolean;
  onClose: () => void;
  image: StoredImageMetadata | null;
  summary: DeleteOrthoSummary | null;
  isLoadingSummary: boolean;
  isProcessing: boolean;
  onConfirm: () => void;
}

export const DeleteOrthoAlert: React.FC<DeleteOrthoAlertProps> = ({
  isOpen,
  onClose,
  image,
  summary,
  isLoadingSummary,
  isProcessing,
  onConfirm,
}) => {
  const { t } = useI18n();
  if (!image) return null;

  const isCorrupted = Boolean(image.is_corrupted);
  const showLayerCleanup = summary?.layer_deleted ?? true;

  return (
    <Dialog
      isOpen={isOpen}
      onClose={isProcessing ? undefined : onClose}
      canEscapeKeyClose={!isProcessing}
      canOutsideClickClose={!isProcessing}
      style={{ width: "460px", maxWidth: "92vw", borderRadius: "16px", overflow: "hidden" }}
    >
      <div className={Classes.DIALOG_BODY} style={{ padding: "24px 24px 16px 24px" }}>
        {/* Dialog Title */}
        <div style={{ marginBottom: "12px" }}>
          <div style={{ fontSize: "16px", fontWeight: 700, color: "var(--text)" }}>
            {t("m03.ortho.deleteTitle")}
          </div>
        </div>

        <p
          style={{
            fontSize: "13px",
            color: "var(--text-body)",
            lineHeight: "1.5",
            margin: "0 0 14px 0",
          }}
        >
          <Rich
            text={t("m03.ortho.deleteConfirm")}
            values={{ name: <strong>"{image.filename}"</strong> }}
          />
        </p>

        {isLoadingSummary ? (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "16px",
              background: "var(--surface-muted)",
              borderRadius: "12px",
              border: "1px solid var(--border)",
              marginBottom: "14px",
            }}
          >
            <Spinner size={16} />
            <span style={{ fontSize: "12px", color: "var(--text-muted)" }}>
              {t("m03.ortho.countingDependents")}
            </span>
          </div>
        ) : (
          <div
            style={{
              background: "var(--surface-muted)",
              border: "1px solid var(--border)",
              borderRadius: "12px",
              padding: "12px 16px",
              fontSize: "12px",
              marginBottom: "14px",
            }}
          >
            <div style={{ fontWeight: 600, color: "var(--text)", marginBottom: "6px" }}>
              {t("m03.ortho.cleanupTitle")}
            </div>
            <ul
              style={{
                margin: 0,
                paddingLeft: "18px",
                color: "var(--text-body)",
                lineHeight: "1.6",
              }}
            >
              {isCorrupted ? (
                <li>{t("m03.ortho.cleanupCorrupted")}</li>
              ) : (
                <li>{t("m03.ortho.cleanupFolder")}</li>
              )}
              {showLayerCleanup && <li>{t("m03.ortho.cleanupLayer")}</li>}
            </ul>
          </div>
        )}
      </div>

      <div className={Classes.DIALOG_FOOTER} style={{ padding: "0 24px 20px 24px" }}>
        <div className={Classes.DIALOG_FOOTER_ACTIONS} style={{ gap: "8px" }}>
          <Button
            minimal
            text={t("common.cancel")}
            disabled={isProcessing}
            onClick={onClose}
            style={{
              background: "var(--surface-chip)",
              color: "var(--text-body)",
              borderRadius: "999px",
              fontWeight: 600,
              padding: "8px 18px",
              outline: "none",
            }}
          />
          <Button
            minimal
            text={isProcessing ? t("m03.common.deleting") : t("m03.common.deletePermanently")}
            loading={isProcessing}
            onClick={onConfirm}
            style={{
              background: "var(--danger)",
              color: "var(--text-inverse)",
              borderRadius: "999px",
              fontWeight: 600,
              padding: "8px 18px",
              boxShadow: "0 2px 8px rgba(239, 68, 68, 0.25)",
              outline: "none",
            }}
          />
        </div>
      </div>
    </Dialog>
  );
};
