import React from "react";
import { Checkbox, Callout, Intent, Tag, Spinner, Icon } from "@blueprintjs/core";
import type { GeotiffInspectionResult } from "../../types/storage";
import { ImportDropzone, type FileSelectionResult } from "./ImportDropzone";
import { ImportMetadataCard } from "./ImportMetadataCard";
import { OrthoBoundingBoxInputs } from "../ortho/OrthoBoundingBoxInputs";
import { useI18n, type MessageKey } from "../../../../lib/i18n";
import { errorKeyFor } from "../../../../lib/i18n/errors";
import { Rich } from "../../../../lib/i18n/Rich";

interface ImportOptionBTabProps {
  selectedTiffFile: FileSelectionResult | null;
  onSelectTiffFile: (file: FileSelectionResult) => void;
  onRemoveTiffFile: () => void;
  isInspectingTiff: boolean;
  tiffInspection: GeotiffInspectionResult | null;
  customNameTiff: string;
  onCustomNameTiffChange: (val: string) => void;
  saveOriginalTiff: boolean;
  onSaveOriginalTiffChange: (val: boolean) => void;
  tiffWest: string;
  onTiffWestChange: (val: string) => void;
  tiffSouth: string;
  onTiffSouthChange: (val: string) => void;
  tiffEast: string;
  onTiffEastChange: (val: string) => void;
  tiffNorth: string;
  onTiffNorthChange: (val: string) => void;
  tiffSouthError: string | null;
  tiffNorthError: string | null;
  tiffWestError: string | null;
  tiffEastError: string | null;
  isBboxEdited: boolean;
  onResetToDetectedBbox: () => void;
  hasMap: boolean;
  onFillTiffFromMap: () => void;
  tiffError: string | null;
  onError: (err: string) => void;
  disabled?: boolean;
}

export const ImportOptionBTab: React.FC<ImportOptionBTabProps> = ({
  selectedTiffFile,
  onSelectTiffFile,
  onRemoveTiffFile,
  isInspectingTiff,
  tiffInspection,
  customNameTiff,
  onCustomNameTiffChange,
  saveOriginalTiff,
  onSaveOriginalTiffChange,
  tiffWest,
  onTiffWestChange,
  tiffSouth,
  onTiffSouthChange,
  tiffEast,
  onTiffEastChange,
  tiffNorth,
  onTiffNorthChange,
  tiffSouthError,
  tiffNorthError,
  tiffWestError,
  tiffEastError,
  isBboxEdited,
  onResetToDetectedBbox,
  hasMap,
  onFillTiffFromMap,
  tiffError,
  onError,
  disabled = false,
}) => {
  const { t } = useI18n();
  return (
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        gap: "14px",
      }}
    >
      {/* 1. SELECT GEOTIFF FILE */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.imp.b.step1")}
        </div>

        {isInspectingTiff ? (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "12px",
              padding: "14px",
              background: "var(--surface-muted)",
              borderRadius: "12px",
            }}
          >
            <Spinner size={20} intent="primary" />
            <span style={{ fontSize: "12px", color: "var(--text-muted)" }}>
              {t("m03.imp.b.reading")}
            </span>
          </div>
        ) : selectedTiffFile ? (
          <ImportMetadataCard
            fileName={selectedTiffFile.name}
            formatTag="GEOTIFF"
            mimeType={selectedTiffFile.mimeType || "image/tiff"}
            dimensions={tiffInspection ? [tiffInspection.width, tiffInspection.height] : undefined}
            fileSizeBytes={tiffInspection?.file_size_bytes ?? selectedTiffFile.size}
            bitDepth={tiffInspection?.bit_depth}
            hasAlpha={tiffInspection?.has_alpha}
            compression={tiffInspection?.compression}
            onRemove={onRemoveTiffFile}
            disabled={disabled}
          />
        ) : (
          <ImportDropzone
            label={t("m03.imp.b.pick")}
            sublabel={t("m03.imp.b.pickSub")}
            allowedExtensions={["tif", "tiff", "geotiff"]}
            filterName={t("m03.imp.b.filter")}
            onFileSelect={onSelectTiffFile}
            onError={onError}
            disabled={disabled}
          />
        )}
      </div>

      {/* 2. CUSTOM LAYER NAME (TAB B) */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.imp.layerName")}
        </div>
        <input
          type="text"
          value={customNameTiff}
          placeholder={t("m03.imp.layerNamePlaceholder")}
          onChange={(e) => onCustomNameTiffChange(e.target.value)}
          disabled={disabled}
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

      {/* 3. "Keep original TIFF file" CHECKBOX */}
      <div
        style={{
          background: saveOriginalTiff ? "var(--warning-tint)" : "var(--surface-muted)",
          padding: "12px",
          borderRadius: "12px",
        }}
      >
        <Checkbox
          checked={saveOriginalTiff}
          onChange={(e) => onSaveOriginalTiffChange(e.currentTarget.checked)}
          label={t("m03.imp.b.keepOriginal")}
          disabled={disabled}
          style={{ marginBottom: "2px", fontWeight: 600 }}
        />
        <div
          style={{
            fontSize: "11px",
            color: saveOriginalTiff ? "var(--warning-text)" : "var(--text-muted)",
            marginLeft: "24px",
            lineHeight: 1.4,
          }}
        >
          {saveOriginalTiff ? (
            <span>
              ⚠️ <strong>{t("m03.imp.b.diskWarnTitle")}</strong> {t("m03.imp.b.diskWarn")}
            </span>
          ) : (
            <span>
              <strong>{t("m03.imp.b.recommendTitle")}</strong> {t("m03.imp.b.recommend")}
            </span>
          )}
        </div>
      </div>

      {/* 4. GEOREFERENCING, DETECTED BBOX ADJUSTMENT, & MANUAL FALLBACK */}
      {selectedTiffFile && !isInspectingTiff && (
        <div style={{ borderTop: "1px solid var(--border)", paddingTop: "12px" }}>
          <div
            style={{
              display: "flex",
              justifyContent: "space-between",
              alignItems: "center",
              marginBottom: "8px",
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
              <span style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-muted)" }}>
                {t("m03.imp.b.step2")}
              </span>
              {tiffInspection?.is_crs_supported && (
                <Tag minimal intent="success" round style={{ fontSize: "10px" }}>
                  {tiffInspection.crs_name || t("m03.imp.b.crsDetected")}
                </Tag>
              )}
              {isBboxEdited && (
                <Tag minimal intent="warning" round style={{ fontSize: "10px" }}>
                  {t("m03.imp.b.adjusted")}
                </Tag>
              )}
            </div>

            <div style={{ display: "flex", gap: "6px" }}>
              {isBboxEdited && tiffInspection?.detected_bounds && (
                <button
                  type="button"
                  disabled={disabled}
                  onClick={onResetToDetectedBbox}
                  title={t("m03.imp.b.resetTitle")}
                  style={{
                    padding: "4px 10px",
                    fontSize: "11px",
                    fontWeight: 600,
                    borderRadius: "999px",
                    border: "none",
                    background: "var(--surface-chip)",
                    color: "var(--text)",
                    cursor: "pointer",
                    display: "flex",
                    alignItems: "center",
                    gap: "4px",
                  }}
                >
                  <Icon icon="reset" size={12} color="var(--text)" />
                  <span>{t("m03.imp.b.reset")}</span>
                </button>
              )}
              {hasMap && (
                <button
                  type="button"
                  disabled={disabled}
                  onClick={onFillTiffFromMap}
                  style={{
                    padding: "4px 10px",
                    fontSize: "11px",
                    fontWeight: 600,
                    borderRadius: "999px",
                    border: "none",
                    background: "var(--surface-chip)",
                    color: "var(--text)",
                    cursor: "pointer",
                    display: "flex",
                    alignItems: "center",
                    gap: "4px",
                  }}
                >
                  <Icon icon="locate" size={12} color="var(--text)" />
                  <span>{t("m03.imp.fromViewport")}</span>
                </button>
              )}
            </div>
          </div>

          {/* MANUAL INPUT FALLBACK WHEN CRS IS UNSUPPORTED / GEOREFERENCING IS MISSING */}
          {tiffInspection && !tiffInspection.is_crs_supported && (
            <div style={{ marginBottom: "10px" }}>
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title={t("m03.imp.b.crsUnsupportedTitle")}
                style={{ fontSize: "11px", padding: "8px 12px" }}
              >
                {(tiffInspection.error_code && errorKeyFor(tiffInspection.error_code)
                  ? t(errorKeyFor(tiffInspection.error_code) as MessageKey, {
                      detail: tiffInspection.error_message ?? "",
                    })
                  : tiffInspection.error_message) || t("m03.imp.b.crsUnsupported")}{" "}
                <Rich
                  text={t("m03.imp.b.crsManualHint")}
                  values={{ button: <strong>{t("m03.imp.fromViewport")}</strong> }}
                />
              </Callout>
            </div>
          )}

          {/* DETECTED BBOX ADJUSTMENT */}
          {tiffInspection?.is_crs_supported && !isBboxEdited && (
            <div
              style={{
                fontSize: "11px",
                color: "var(--text-muted)",
                marginBottom: "8px",
                lineHeight: 1.35,
              }}
            >
              {t("m03.imp.b.extracted")}
            </div>
          )}

          <OrthoBoundingBoxInputs
            hideHeader
            westStr={tiffWest}
            setWestStr={onTiffWestChange}
            southStr={tiffSouth}
            setSouthStr={onTiffSouthChange}
            eastStr={tiffEast}
            setEastStr={onTiffEastChange}
            northStr={tiffNorth}
            setNorthStr={onTiffNorthChange}
            westError={tiffWestError}
            southError={tiffSouthError}
            eastError={tiffEastError}
            northError={tiffNorthError}
            disabled={disabled}
          />
        </div>
      )}

      {tiffError && (
        <Callout
          intent={Intent.DANGER}
          icon="error"
          style={{ fontSize: "12px", padding: "8px 12px" }}
        >
          {tiffError}
        </Callout>
      )}
    </div>
  );
};
