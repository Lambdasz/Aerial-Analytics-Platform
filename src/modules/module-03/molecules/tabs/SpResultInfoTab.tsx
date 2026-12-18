import React from "react";
import { Button, Tag, Icon } from "@blueprintjs/core";
import type { SpatialResultSummary } from "../../types/spatialResult";
import { GeomTypePill } from "../../atoms/GeomTypePill";
import { ResultPhoto } from "../ResultPhoto";
import { isValidHexColor } from "../../lib/fieldValidation";
import { useI18n, type MessageKey } from "../../../../lib/i18n";

interface SpResultInfoTabProps {
  item: SpatialResultSummary;
  name: string;
  onNameChange: (val: string) => void;
  displayColor: string;
  onDisplayColorChange: (val: string) => void;
  icon: string;
  onIconChange: (val: string) => void;
  imageAction: "keep" | "delete" | "replace";
  previewUrl: string | null;
  selectedFileName: string | null;
  onSelectFile: () => void;
  onDeletePhoto: () => void;
  onResetPhoto: () => void;
  fileInputRef: React.RefObject<HTMLInputElement | null>;
  onFileInputChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
  isSubmitting?: boolean;
}

const COLOR_PRESETS = [
  "#2ecc40", // Bright green
  "#0074d9", // Blue
  "#ff851b", // Orange
  "#e74c3c", // Red
  "#b10dc9", // Purple
  "#39cccc", // Teal
  "#ffdc00", // Yellow
];

const KNOWN_ICONS: ReadonlyArray<{ value: string; labelKey: MessageKey }> = [
  { value: "", labelKey: "m03.sp.icon.default" },
  { value: "tree_marker", labelKey: "m03.sp.icon.tree" },
];

export const SpResultInfoTab: React.FC<SpResultInfoTabProps> = ({
  item,
  name,
  onNameChange,
  displayColor,
  onDisplayColorChange,
  icon,
  onIconChange,
  imageAction,
  previewUrl,
  selectedFileName,
  onSelectFile,
  onDeletePhoto,
  onResetPhoto,
  fileInputRef,
  onFileInputChange,
  isSubmitting = false,
}) => {
  const { t } = useI18n();
  const isPointGeom = item.geom_type === "Point";

  const isCustomIcon = Boolean(icon) && !KNOWN_ICONS.some((ki) => ki.value === icon);
  const iconOptions = KNOWN_ICONS.map((ki) => ({ value: ki.value, label: t(ki.labelKey) }));
  if (isCustomIcon) {
    iconOptions.push({ value: icon, label: t("m03.sp.icon.custom", { icon }) });
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
      {/* Immutable Metadata Summary */}
      <div
        style={{
          background: "var(--surface-muted)",
          borderRadius: "12px",
          padding: "12px 16px",
          display: "grid",
          gridTemplateColumns: "1fr 1fr 1fr",
          gap: "8px",
          fontSize: "12px",
        }}
      >
        <div>
          <span style={{ color: "var(--text-muted)" }}>{t("m03.sp.info.layerId")}</span>{" "}
          <code style={{ fontSize: "11px", color: "var(--text)" }}>{item.id}</code>
        </div>
        <div>
          <span style={{ color: "var(--text-muted)" }}>{t("m03.sp.info.geometry")}</span>{" "}
          <GeomTypePill geomType={item.geom_type} />
        </div>
        <div>
          <span style={{ color: "var(--text-muted)" }}>{t("m03.sp.info.featureCount")}</span>{" "}
          <strong style={{ color: "var(--text)" }}>
            {t("m03.sp.features", { count: item.feature_count })}
          </strong>
        </div>
      </div>

      {/* Layer Name */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.sp.info.name")}
        </div>
        <input
          id="layer-name-input"
          type="text"
          value={name}
          onChange={(e) => onNameChange(e.target.value)}
          placeholder={t("m03.sp.info.namePlaceholder")}
          disabled={isSubmitting}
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
        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
          {t("m03.sp.info.nameHelp")}
        </div>
      </div>

      {/* Icon Dropdown (Point geometry only) */}
      {isPointGeom && (
        <div>
          <div
            style={{
              fontSize: "12px",
              fontWeight: 600,
              color: "var(--text-muted)",
              marginBottom: "6px",
            }}
          >
            {t("m03.sp.info.icon")}
          </div>
          <select
            id="layer-icon-select"
            value={icon}
            onChange={(e) => onIconChange(e.target.value)}
            disabled={isSubmitting}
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
            {iconOptions.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
            {t("m03.sp.info.iconHelp")}
          </div>
        </div>
      )}

      {/* Display Color */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.sp.info.color")}
        </div>
        <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
          <div
            style={{
              width: "34px",
              height: "34px",
              borderRadius: "8px",
              backgroundColor: isValidHexColor(displayColor)
                ? displayColor
                : "var(--surface-hover)",
              border: "none",
              boxShadow: "0 1px 3px rgba(0,0,0,0.1)",
              flexShrink: 0,
            }}
          />
          <input
            id="layer-color-input"
            type="text"
            value={displayColor}
            onChange={(e) => onDisplayColorChange(e.target.value)}
            placeholder="#2ecc40"
            disabled={isSubmitting}
            style={{
              width: "110px",
              padding: "8px 12px",
              fontSize: "13px",
              background: "var(--surface-muted)",
              border: "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          {/* Preset Palette */}
          <div
            style={{
              display: "flex",
              gap: "6px",
              flexWrap: "wrap",
              alignItems: "center",
            }}
          >
            {COLOR_PRESETS.map((c) => (
              <button
                key={c}
                type="button"
                onClick={() => onDisplayColorChange(c)}
                style={{
                  width: "24px",
                  height: "24px",
                  borderRadius: "6px",
                  backgroundColor: c,
                  border:
                    displayColor.toLowerCase() === c.toLowerCase()
                      ? "2px solid var(--text)"
                      : "none",
                  cursor: "pointer",
                  padding: 0,
                }}
              />
            ))}
          </div>
        </div>
        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
          {t("m03.sp.info.colorHelp")}
        </div>
      </div>

      {/* Layer Photo Settings */}
      <div>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.sp.info.photo")}
        </div>
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: "14px",
            padding: "14px",
            borderRadius: "12px",
            background: "var(--surface-muted)",
          }}
        >
          <div style={{ flexShrink: 0 }}>
            {imageAction === "delete" ? (
              <div
                style={{
                  width: 72,
                  height: 56,
                  borderRadius: 8,
                  background: "var(--surface-chip)",
                  border: "1px dashed var(--border-strong)",
                  display: "flex",
                  flexDirection: "column",
                  alignItems: "center",
                  justifyContent: "center",
                  color: "var(--text-subtle)",
                }}
              >
                <Icon icon="media" size={20} />
                <span style={{ fontSize: 10, marginTop: 2, fontWeight: 500 }}>
                  {t("m03.thumb.noImage")}
                </span>
              </div>
            ) : (
              <ResultPhoto
                resultId={item.id}
                imageUrl={previewUrl}
                size="medium"
                alt={t("m03.sp.info.photoAlt")}
              />
            )}
          </div>

          <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: "6px" }}>
            <div style={{ fontSize: "12px" }}>
              {imageAction === "delete" && (
                <Tag intent="danger" minimal style={{ fontSize: "11px" }}>
                  {t("m03.sp.info.photoWillDelete")}
                </Tag>
              )}
              {imageAction === "replace" && (
                <Tag intent="success" minimal style={{ fontSize: "11px" }}>
                  {t("m03.sp.info.newPhoto", { name: selectedFileName ?? "" })}
                </Tag>
              )}
              {imageAction === "keep" && (
                <span style={{ color: "var(--text-muted)" }}>
                  {previewUrl ? t("m03.sp.info.photoActive") : t("m03.sp.info.noPhoto")}
                </span>
              )}
            </div>

            <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
              <Button
                icon="upload"
                small
                minimal
                text={previewUrl ? t("m03.sp.info.replacePhoto") : t("m03.sp.info.uploadPhoto")}
                onClick={onSelectFile}
                disabled={isSubmitting}
                style={{
                  background: "var(--surface)",
                  color: "var(--text)",
                  borderRadius: "999px",
                  padding: "4px 12px",
                  boxShadow: "0 1px 3px rgba(0,0,0,0.06)",
                  fontWeight: 600,
                }}
              />
              {previewUrl && imageAction !== "delete" && (
                <Button
                  icon="trash"
                  small
                  minimal
                  text={t("m03.sp.info.deletePhoto")}
                  onClick={onDeletePhoto}
                  disabled={isSubmitting}
                  style={{
                    background: "var(--surface-chip)",
                    color: "var(--text-body)",
                    borderRadius: "999px",
                    padding: "4px 12px",
                    fontWeight: 600,
                  }}
                />
              )}
              {imageAction !== "keep" && (
                <Button
                  icon="undo"
                  small
                  minimal
                  text={t("m03.sp.info.undoPhoto")}
                  onClick={onResetPhoto}
                  disabled={isSubmitting}
                  style={{
                    background: "var(--surface-chip)",
                    color: "var(--text-body)",
                    borderRadius: "999px",
                    padding: "4px 12px",
                    fontWeight: 600,
                  }}
                />
              )}
            </div>
          </div>

          <input
            ref={fileInputRef}
            type="file"
            accept="image/jpeg,image/png,image/webp"
            style={{ display: "none" }}
            onChange={onFileInputChange}
          />
        </div>
        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
          {t("m03.sp.info.photoHelp")}
        </div>
      </div>
    </div>
  );
};
