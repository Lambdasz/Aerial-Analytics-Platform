import React, { useState } from "react";
import { Button, Callout, Classes, Dialog } from "@blueprintjs/core";
import type { StoredImageMetadata, UpdateOrthoImageParams } from "../../types/storage";
import { OrthoBoundingBoxInputs } from "../../molecules/ortho/OrthoBoundingBoxInputs";
import { useI18n } from "../../../../lib/i18n";
import { localizeError } from "../../../../lib/i18n/errors";

interface CurrentMapBounds {
  west: number;
  south: number;
  east: number;
  north: number;
}

interface EditOrthoModalProps {
  isOpen: boolean;
  onClose: () => void;
  image: StoredImageMetadata | null;
  getCurrentMapBounds?: () => CurrentMapBounds | null;
  onSave: (params: UpdateOrthoImageParams) => Promise<void>;
  isSubmitting?: boolean;
}

export const EditOrthoModal: React.FC<EditOrthoModalProps> = ({
  isOpen,
  onClose,
  image,
  getCurrentMapBounds,
  onSave,
  isSubmitting = false,
}) => {
  const { t, formatDateTime } = useI18n();
  const [filename, setFilename] = useState("");
  const [southStr, setSouthStr] = useState("");
  const [westStr, setWestStr] = useState("");
  const [northStr, setNorthStr] = useState("");
  const [eastStr, setEastStr] = useState("");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [lastImageId, setLastImageId] = useState<string | null>(null);

  if (image && image.id !== lastImageId) {
    setLastImageId(image.id ?? null);
    setFilename(image.filename || "");
    const b = image.bounds && image.bounds.length === 2 ? image.bounds : null;
    setSouthStr(b ? String(b[0][0]) : "");
    setWestStr(b ? String(b[0][1]) : "");
    setNorthStr(b ? String(b[1][0]) : "");
    setEastStr(b ? String(b[1][1]) : "");
    setErrorMessage(null);
  }

  const handleUseCurrentView = () => {
    if (!getCurrentMapBounds) return;
    const b = getCurrentMapBounds();
    if (!b) return;
    setWestStr(String(b.west));
    setSouthStr(String(b.south));
    setEastStr(String(b.east));
    setNorthStr(String(b.north));
    setErrorMessage(null);
  };

  const validate = (): string | null => {
    if (!filename.trim()) return t("m03.ortho.err.nameRequired");
    const [w, s, e, n] = [Number(westStr), Number(southStr), Number(eastStr), Number(northStr)];
    if ([w, s, e, n].some((v) => Number.isNaN(v))) return t("m03.ortho.err.bboxNumbers");
    if (w < -180 || w > 180 || e < -180 || e > 180) return t("m03.ortho.err.lonRange");
    if (s < -90 || s > 90 || n < -90 || n > 90) return t("m03.ortho.err.latRange");
    if (w >= e) return t("m03.ortho.err.westEast");
    if (s >= n) return t("m03.ortho.err.southNorth");
    return null;
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!image?.id) return;
    const validationErr = validate();
    if (validationErr) {
      setErrorMessage(validationErr);
      return;
    }
    setErrorMessage(null);
    void onSave({
      id: image.id,
      filename: filename.trim(),
      west: Number(westStr.trim()),
      south: Number(southStr.trim()),
      east: Number(eastStr.trim()),
      north: Number(northStr.trim()),
    }).catch((err: unknown) => {
      setErrorMessage(localizeError(err));
    });
  };

  return (
    <Dialog
      isOpen={isOpen && Boolean(image)}
      onClose={isSubmitting ? undefined : onClose}
      title={t("m03.ortho.editTitle")}
      icon="edit"
      style={{ width: "480px", borderRadius: "16px" }}
    >
      {image && (
        <form onSubmit={handleSubmit}>
          <div className={Classes.DIALOG_BODY} style={{ padding: "16px 20px" }}>
            {errorMessage && (
              <Callout intent="danger" style={{ marginBottom: "16px", borderRadius: "10px" }}>
                {errorMessage}
              </Callout>
            )}
            <div
              style={{
                padding: "10px 14px",
                background: "var(--surface-muted)",
                borderRadius: "10px",
                marginBottom: "14px",
                fontSize: "12px",
                color: "var(--text-muted)",
                display: "flex",
                justifyContent: "space-between",
              }}
            >
              <div>
                ID: <code style={{ fontSize: "11px", color: "var(--text)" }}>{image.id}</code>
              </div>
              <div>
                {t("m03.ortho.imported")}{" "}
                <strong style={{ color: "var(--text)" }}>
                  {image.imported_at ? formatDateTime(image.imported_at) : "-"}
                </strong>
              </div>
            </div>
            <div>
              <div
                style={{
                  fontSize: "12px",
                  fontWeight: 600,
                  color: "var(--text-muted)",
                  marginBottom: "6px",
                }}
              >
                {t("m03.ortho.displayName")} <span style={{ color: "var(--danger-text)" }}>*</span>
              </div>
              <input
                id="ortho-filename"
                type="text"
                placeholder={t("m03.ortho.displayNamePlaceholder")}
                value={filename}
                disabled={isSubmitting}
                onChange={(e) => setFilename(e.target.value)}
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
            <OrthoBoundingBoxInputs
              westStr={westStr}
              setWestStr={setWestStr}
              southStr={southStr}
              setSouthStr={setSouthStr}
              eastStr={eastStr}
              setEastStr={setEastStr}
              northStr={northStr}
              setNorthStr={setNorthStr}
              disabled={isSubmitting}
              onUseCurrentView={getCurrentMapBounds ? handleUseCurrentView : undefined}
            />
          </div>
          <div className={Classes.DIALOG_FOOTER}>
            <div className={Classes.DIALOG_FOOTER_ACTIONS}>
              <Button
                text={t("common.cancel")}
                minimal
                disabled={isSubmitting}
                onClick={onClose}
                style={{
                  borderRadius: "999px",
                  background: "var(--surface-chip)",
                  color: "var(--text-body)",
                  fontWeight: 600,
                  padding: "6px 16px",
                }}
              />
              <Button
                minimal
                type="submit"
                icon="saved"
                text={t("m03.common.saveChanges")}
                loading={isSubmitting}
                style={{
                  borderRadius: "999px",
                  background: "var(--surface-inverse)",
                  color: "var(--text-inverse)",
                  fontWeight: 600,
                  padding: "6px 18px",
                  boxShadow: "0 2px 8px rgba(15,23,42,0.15)",
                }}
              />
            </div>
          </div>
        </form>
      )}
    </Dialog>
  );
};
