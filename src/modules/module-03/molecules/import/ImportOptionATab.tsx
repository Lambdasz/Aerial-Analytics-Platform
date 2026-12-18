import React from "react";
import { Checkbox, Callout, Intent, Icon } from "@blueprintjs/core";
import { ImportDropzone, type FileSelectionResult } from "./ImportDropzone";
import { ImportMetadataCard } from "./ImportMetadataCard";
import { OrthoBoundingBoxInputs } from "../ortho/OrthoBoundingBoxInputs";
import { useI18n } from "../../../../lib/i18n";

interface ImportOptionATabProps {
  selectedFile: FileSelectionResult | null;
  onSelectFile: (file: FileSelectionResult) => void;
  onRemoveFile: () => void;
  imgDimensions: [number, number] | null;
  customName: string;
  onCustomNameChange: (val: string) => void;
  saveOriginal: boolean;
  onSaveOriginalChange: (val: boolean) => void;
  useManualBounds: boolean;
  onUseManualBoundsChange: (val: boolean) => void;
  south: string;
  onSouthChange: (val: string) => void;
  north: string;
  onNorthChange: (val: string) => void;
  west: string;
  onWestChange: (val: string) => void;
  east: string;
  onEastChange: (val: string) => void;
  southError: string | null;
  northError: string | null;
  westError: string | null;
  eastError: string | null;
  aspectRatioWarning: string | null;
  hasMap: boolean;
  onFillFromMap: () => void;
  errorMessage: string | null;
  onError: (err: string) => void;
  idctQuality?: number;
  onIdctQualityChange?: (val: number) => void;
  disabled?: boolean;
}

export const ImportOptionATab: React.FC<ImportOptionATabProps> = ({
  selectedFile,
  onSelectFile,
  onRemoveFile,
  imgDimensions,
  customName,
  onCustomNameChange,
  saveOriginal,
  onSaveOriginalChange,
  useManualBounds,
  onUseManualBoundsChange,
  south,
  onSouthChange,
  north,
  onNorthChange,
  west,
  onWestChange,
  east,
  onEastChange,
  southError,
  northError,
  westError,
  eastError,
  aspectRatioWarning,
  hasMap,
  onFillFromMap,
  errorMessage,
  onError,
  idctQuality = 80,
  onIdctQualityChange,
  disabled = false,
}) => {
  const { t } = useI18n();
  const [internalQuality, setInternalQuality] = React.useState(idctQuality);
  const currentQuality = onIdctQualityChange ? idctQuality : internalQuality;
  const handleQualityChange = (val: number) => {
    setInternalQuality(val);
    onIdctQualityChange?.(val);
  };

  return (
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        gap: "14px",
      }}
    >
      {/* 1. SELECT IMAGE FILE */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.imp.a.step1")}
        </div>
        {selectedFile ? (
          <ImportMetadataCard
            fileName={selectedFile.name}
            formatTag={selectedFile.ext}
            mimeType={selectedFile.mimeType}
            dimensions={imgDimensions}
            fileSizeBytes={selectedFile.size}
            onRemove={onRemoveFile}
            disabled={disabled}
          />
        ) : (
          <ImportDropzone
            label={t("m03.imp.a.pick")}
            sublabel={t("m03.imp.a.pickSub")}
            allowedExtensions={["jpg", "jpeg", "png"]}
            filterName={t("m03.imp.a.filter")}
            onFileSelect={onSelectFile}
            onError={onError}
            disabled={disabled}
          />
        )}
      </div>

      {/* IDCT COMPRESSION SLIDER */}
      <div
        style={{
          background: "var(--surface-muted)",
          padding: "12px 14px",
          borderRadius: "12px",
        }}
      >
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginBottom: "6px",
          }}
        >
          <span style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-body)" }}>
            {t("m03.imp.a.quality")}
          </span>
          <span
            style={{
              fontSize: "12px",
              fontWeight: 700,
              color: "var(--text)",
              background: "var(--surface-hover)",
              padding: "2px 8px",
              borderRadius: "6px",
            }}
          >
            {currentQuality}%
          </span>
        </div>
        <input
          type="range"
          min={50}
          max={95}
          step={5}
          value={currentQuality}
          onChange={(e) => handleQualityChange(Number(e.target.value))}
          disabled={disabled}
          style={{
            width: "100%",
            accentColor: "var(--accent)",
            cursor: disabled ? "not-allowed" : "pointer",
          }}
        />
        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
          {t("m03.imp.a.qualityHelp")}
        </div>
      </div>

      {/* 2. CUSTOM LAYER NAME */}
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
          value={customName}
          placeholder={t("m03.imp.layerNamePlaceholder")}
          onChange={(e) => onCustomNameChange(e.target.value)}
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

      {/* 3. KEEP ORIGINAL CHECKBOX */}
      <div
        style={{
          background: "var(--surface-muted)",
          padding: "12px",
          borderRadius: "12px",
        }}
      >
        <Checkbox
          checked={saveOriginal}
          onChange={(e) => onSaveOriginalChange(e.currentTarget.checked)}
          label={t("m03.imp.a.keepOriginal")}
          disabled={disabled}
          style={{ marginBottom: "2px", fontWeight: 600 }}
        />
        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginLeft: "24px" }}>
          {saveOriginal ? t("m03.imp.a.keepOriginalOn") : t("m03.imp.a.keepOriginalOff")}
        </div>
      </div>

      {/* 4. COORDINATE DETECTION & MANUAL BOUNDS */}
      <div style={{ borderTop: "1px solid var(--border)", paddingTop: "12px" }}>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginBottom: "8px",
          }}
        >
          <div style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-muted)" }}>
            {t("m03.imp.a.step2")}
          </div>
          {hasMap && (
            <button
              type="button"
              disabled={disabled}
              onClick={onFillFromMap}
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

        <Checkbox
          checked={useManualBounds}
          onChange={(e) => onUseManualBoundsChange(e.currentTarget.checked)}
          label={t("m03.imp.a.manualBounds")}
          disabled={disabled}
          style={{ fontSize: "12px", marginBottom: useManualBounds ? "10px" : "4px" }}
        />

        {!useManualBounds ? (
          <div
            style={{
              fontSize: "11px",
              color: "var(--text-muted)",
              fontStyle: "italic",
              background: "var(--surface-muted)",
              padding: "10px 12px",
              borderRadius: "10px",
            }}
          >
            {t("m03.imp.a.autoDetect")}
          </div>
        ) : (
          <OrthoBoundingBoxInputs
            hideHeader
            westStr={west}
            setWestStr={onWestChange}
            southStr={south}
            setSouthStr={onSouthChange}
            eastStr={east}
            setEastStr={onEastChange}
            northStr={north}
            setNorthStr={onNorthChange}
            westError={westError}
            southError={southError}
            eastError={eastError}
            northError={northError}
            disabled={disabled}
          >
            {aspectRatioWarning && (
              <div style={{ marginTop: "2px" }}>
                <Callout
                  intent={Intent.WARNING}
                  icon="warning-sign"
                  style={{ fontSize: "11px", padding: "8px 12px" }}
                >
                  {aspectRatioWarning}
                </Callout>
              </div>
            )}
          </OrthoBoundingBoxInputs>
        )}
      </div>

      {errorMessage && (
        <Callout
          intent={Intent.DANGER}
          icon="error"
          style={{ fontSize: "12px", padding: "8px 12px" }}
        >
          {errorMessage}
        </Callout>
      )}
    </div>
  );
};
