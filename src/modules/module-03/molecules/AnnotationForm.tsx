import React from "react";
import { Button } from "@blueprintjs/core";
import { AnnotationShapeSelector } from "./annotation/AnnotationShapeSelector";
import {
  AnnotationCoordModeSelector,
  type CoordMode,
} from "./annotation/AnnotationCoordModeSelector";
import { AnnotationManualCoordInputs } from "./annotation/AnnotationManualCoordInputs";
import { AnnotationMapPickControl } from "./annotation/AnnotationMapPickControl";
import type { AnnotationGeomType } from "../types/layer";
import { useI18n } from "../../../lib/i18n";

export type { AnnotationGeomType };

interface AnnotationFormProps {
  annotationText: string;
  geomType: AnnotationGeomType;
  latitude: string;
  longitude: string;
  manualCoordsText: string;
  coordMode: CoordMode;
  isPickingLocation: boolean;
  hasGeometry: boolean;
  geometrySummary?: string;
  isEditing?: boolean;
  isSubmitting?: boolean;
  error?: string | null;
  onTextChange: (text: string) => void;
  onGeomTypeChange: (type: AnnotationGeomType) => void;
  onLatitudeChange: (lat: string) => void;
  onLongitudeChange: (lng: string) => void;
  onManualCoordsChange: (coords: string) => void;
  onCoordModeChange: (mode: CoordMode) => void;
  onTogglePickLocation: () => void;
  onClearGeometry: () => void;
  onSubmit: () => void;
  onCancel?: () => void;
}

/**
 * Form orchestrator for creating and editing spatial annotations.
 * Integrates shape selector, coordinate mode, map picker controls, and manual inputs.
 */
export const AnnotationForm: React.FC<AnnotationFormProps> = ({
  annotationText,
  geomType,
  latitude,
  longitude,
  manualCoordsText,
  coordMode,
  isPickingLocation,
  hasGeometry,
  geometrySummary,
  isEditing = false,
  isSubmitting = false,
  error,
  onTextChange,
  onGeomTypeChange,
  onLatitudeChange,
  onLongitudeChange,
  onManualCoordsChange,
  onCoordModeChange,
  onTogglePickLocation,
  onClearGeometry,
  onSubmit,
  onCancel,
}) => {
  const { t } = useI18n();
  const isSubmitDisabled = isSubmitting || !annotationText.trim() || !hasGeometry;

  return (
    <div>
      <div style={{ display: "flex", alignItems: "center", marginBottom: "14px" }}>
        <span style={{ fontWeight: 700, fontSize: "14px", color: "var(--text)" }}>
          {isEditing ? t("m03.ann.editTitle") : t("m03.ann.createTitle")}
        </span>
      </div>

      <div style={{ marginBottom: "14px" }}>
        <div
          style={{
            fontSize: "12px",
            fontWeight: 600,
            color: "var(--text-muted)",
            marginBottom: "6px",
          }}
        >
          {t("m03.ann.noteLabel")} <span style={{ color: "var(--danger-text)" }}>*</span>
        </div>
        <div
          style={{ background: "var(--surface-muted)", borderRadius: "10px", padding: "10px 12px" }}
        >
          <textarea
            placeholder={t("m03.ann.notePlaceholder")}
            value={annotationText}
            onChange={(e) => onTextChange(e.target.value)}
            disabled={isSubmitting}
            style={{
              width: "100%",
              minHeight: "56px",
              border: "none",
              outline: "none",
              background: "transparent",
              color: "var(--text)",
              fontSize: "13px",
              fontFamily: "var(--font-sf-pro-text)",
              resize: "vertical",
            }}
          />
        </div>
      </div>

      <AnnotationShapeSelector
        geomType={geomType}
        onChange={onGeomTypeChange}
        disabled={isSubmitting || isPickingLocation}
      />
      <AnnotationCoordModeSelector
        coordMode={coordMode}
        onChange={onCoordModeChange}
        disabled={isSubmitting || isPickingLocation}
      />

      {coordMode === "map" ? (
        <AnnotationMapPickControl
          geomType={geomType}
          isPickingLocation={isPickingLocation}
          hasGeometry={hasGeometry}
          latitude={latitude}
          longitude={longitude}
          geometrySummary={geometrySummary}
          disabled={isSubmitting}
          onTogglePickLocation={onTogglePickLocation}
          onClearGeometry={onClearGeometry}
        />
      ) : (
        <AnnotationManualCoordInputs
          geomType={geomType}
          latitude={latitude}
          longitude={longitude}
          manualCoordsText={manualCoordsText}
          hasGeometry={hasGeometry}
          geometrySummary={geometrySummary}
          disabled={isSubmitting}
          onLatitudeChange={onLatitudeChange}
          onLongitudeChange={onLongitudeChange}
          onManualCoordsChange={onManualCoordsChange}
        />
      )}

      {error && (
        <div
          style={{
            marginBottom: "12px",
            background: "var(--danger-tint)",
            color: "var(--danger-text)",
            borderRadius: "10px",
            padding: "10px 12px",
            fontSize: "12px",
            fontWeight: 500,
          }}
        >
          {error}
        </div>
      )}

      <div style={{ display: "flex", gap: "8px", marginTop: "14px" }}>
        {onCancel && (
          <Button
            minimal
            text={t("common.cancel")}
            onClick={onCancel}
            disabled={isSubmitting}
            style={{
              borderRadius: "10px",
              background: "var(--surface-chip)",
              color: "var(--text-body)",
              fontWeight: 600,
              padding: "8px 14px",
              fontSize: "12px",
            }}
          />
        )}
        <Button
          minimal
          icon={isEditing ? "floppy-disk" : "add"}
          text={
            isSubmitting
              ? isEditing
                ? t("m03.ann.savingChanges")
                : t("m03.ann.saving")
              : isEditing
                ? t("m03.common.saveChanges")
                : t("m03.ann.save")
          }
          onClick={onSubmit}
          loading={isSubmitting}
          disabled={isSubmitDisabled}
          style={{
            flex: 1,
            borderRadius: "10px",
            background: isSubmitDisabled ? "var(--surface-chip)" : "var(--surface-inverse)",
            color: isSubmitDisabled ? "var(--text-subtle)" : "var(--text-inverse)",
            fontWeight: 600,
            padding: "8px 14px",
            fontSize: "12px",
          }}
        />
      </div>
    </div>
  );
};
