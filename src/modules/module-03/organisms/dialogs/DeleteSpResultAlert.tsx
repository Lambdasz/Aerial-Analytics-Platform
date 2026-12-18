import React from "react";
import { Dialog, Button, Spinner, Classes } from "@blueprintjs/core";
import type { DeleteSpatialResultSummary, SpatialResultSummary } from "../../types/spatialResult";
import { useI18n } from "../../../../lib/i18n";
import { Rich } from "../../../../lib/i18n/Rich";

interface DeleteSpResultAlertProps {
  isOpen: boolean;
  item: SpatialResultSummary | null;
  dependents: DeleteSpatialResultSummary | null;
  isLoadingCount: boolean;
  isDeleting: boolean;
  onClose: () => void;
  onConfirm: () => void;
}

export const DeleteSpResultAlert: React.FC<DeleteSpResultAlertProps> = ({
  isOpen,
  item,
  dependents,
  isLoadingCount,
  isDeleting,
  onClose,
  onConfirm,
}) => {
  const { t } = useI18n();
  if (!item) return null;

  return (
    <Dialog
      isOpen={isOpen}
      onClose={isDeleting ? undefined : onClose}
      canEscapeKeyClose={!isDeleting}
      canOutsideClickClose={!isDeleting}
      style={{ width: "460px", maxWidth: "92vw", borderRadius: "16px", overflow: "hidden" }}
    >
      <div className={Classes.DIALOG_BODY} style={{ padding: "24px 24px 16px 24px" }}>
        {/* Dialog Title */}
        <div style={{ marginBottom: "12px" }}>
          <div style={{ fontSize: "16px", fontWeight: 700, color: "var(--text)" }}>
            {t("m03.sp.deleteTitle")}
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
            text={t("m03.sp.deleteConfirm")}
            values={{ name: <strong>"{item.layer_name || item.id}"</strong> }}
          />
        </p>

        {isLoadingCount ? (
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
              {t("m03.sp.checkingDependents")}
            </span>
          </div>
        ) : item.is_corrupted ? (
          <div
            style={{
              background: "var(--surface-muted)",
              border: "1px solid var(--border)",
              borderRadius: "12px",
              padding: "12px 16px",
              fontSize: "12px",
              color: "var(--danger-text)",
              marginBottom: "14px",
            }}
          >
            {t("m03.sp.cleanupCorrupted")}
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
              {t("m03.sp.cleanupTitle")}
            </div>
            <ul
              style={{
                margin: 0,
                paddingLeft: "18px",
                color: "var(--text-body)",
                lineHeight: "1.6",
              }}
            >
              <li>
                {t("m03.sp.cleanupFeatures", {
                  count: dependents?.feature_count ?? item.feature_count,
                })}
              </li>
              <li>{t("m03.sp.cleanupLayers", { count: dependents?.layers_removed ?? 1 })}</li>
            </ul>
          </div>
        )}

        {/* Referenced photo notice */}
        {item.thumbnail_url && !item.is_corrupted && (
          <p
            style={{
              fontSize: "11px",
              color: "var(--text-muted)",
              margin: 0,
              lineHeight: "1.4",
              wordBreak: "break-all",
              overflowWrap: "anywhere",
            }}
          >
            <Rich
              text={t("m03.sp.sharedPhotoNote")}
              values={{
                path: (
                  <code style={{ wordBreak: "break-all", overflowWrap: "anywhere" }}>
                    {item.thumbnail_url}
                  </code>
                ),
              }}
            />
          </p>
        )}
      </div>

      <div className={Classes.DIALOG_FOOTER} style={{ padding: "0 24px 20px 24px" }}>
        <div className={Classes.DIALOG_FOOTER_ACTIONS} style={{ gap: "8px" }}>
          <Button
            minimal
            text={t("common.cancel")}
            disabled={isDeleting}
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
            text={isDeleting ? t("m03.common.deleting") : t("m03.common.deletePermanently")}
            loading={isDeleting}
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
