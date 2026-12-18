import React from "react";
import * as L from "leaflet";
import { Button } from "@blueprintjs/core";
import { useAoiModalWorkflow } from "../hooks/useAoiModalWorkflow";
import { AoiInteractiveBanner } from "../molecules/aoi/AoiInteractiveBanner";
import { AoiListSection } from "./AoiListSection";
import { AoiModal } from "./dialogs/AoiModal";
import type { AoiFeature } from "../types/aoi";
import type { EntityCreateScope } from "../lib/sessionOverlays";
import { useI18n } from "../../../lib/i18n";

interface AoiToolbarProps {
  map: L.Map | null;
  /** Scoped active AOI list from the Single Source of Truth (`MapExplorer`). */
  savedAois: AoiFeature[];
  isLoadingAois?: boolean;
  /** Target `(projectId, sessionId)` scope for newly drawn AOIs. */
  createScope?: EntityCreateScope;
  /** Target session context label shown in the AOI tab header. */
  createScopeLabel?: string | null;
  onAnalyzeAoi?: (aoi: AoiFeature, anchorRect?: DOMRect) => void;
}

/**
 * Header toolbar and orchestrator for creating / modifying Areas of Interest (AOIs).
 * Delegates modal form logic to useAoiModalWorkflow, the interactive banner to
 * AoiInteractiveBanner, and card list rendering to AoiListSection.
 */
export const AoiToolbar: React.FC<AoiToolbarProps> = ({
  map,
  savedAois,
  isLoadingAois = false,
  createScope,
  createScopeLabel,
  onAnalyzeAoi,
}) => {
  const { t } = useI18n();
  const {
    isDrawing,
    isModifyingPolygon,
    isModalOpen,
    editingAoi,
    handleOpenCreateModal,
    handleFocusAoi,
    handleStartEdit,
    handleDeleteAoi,
    handleCancelDrawing,
    handleCancelModifyPolygon,
    handleFinishModifyPolygon,
    modalProps,
  } = useAoiModalWorkflow({ map, createScope });

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
      {/* Unified Page Header */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          gap: "8px",
          paddingBottom: "8px",
          borderBottom: "1px solid var(--border)",
        }}
      >
        <div>
          <div style={{ fontSize: "14px", fontWeight: 700, color: "var(--text)" }}>
            {t("m03.aoi.title")}
          </div>
          {createScopeLabel && (
            <div style={{ fontSize: "10.5px", color: "var(--text-muted)", marginTop: "2px" }}>
              {createScopeLabel}
            </div>
          )}
        </div>
        <span
          style={{ fontSize: "11px", color: "var(--text-muted)", fontWeight: 500, flexShrink: 0 }}
        >
          {t("m03.aoi.savedCount", { count: savedAois.length })}
        </span>
      </div>

      {/* Primary Button to Create Area Boundary (Opens Modal) */}
      <Button
        minimal
        icon="add"
        text={t("m03.aoi.create")}
        onClick={handleOpenCreateModal}
        style={{
          width: "100%",
          padding: "10px 16px",
          fontSize: "13px",
          fontWeight: 600,
          background: "var(--surface-inverse)",
          color: "var(--text-inverse)",
          borderRadius: "12px",
          boxShadow: "0 2px 8px rgba(15, 23, 42, 0.12)",
          outline: "none",
        }}
      />

      {/* Interactive Guide Banner while Drawing New or Reshaping Polygon Vertices */}
      <AoiInteractiveBanner
        isDrawing={isDrawing}
        isModifyingPolygon={isModifyingPolygon}
        onCancelDrawing={handleCancelDrawing}
        onCancelModifyPolygon={handleCancelModifyPolygon}
        onFinishModifyPolygon={handleFinishModifyPolygon}
      />

      {/* AOI List Subsection */}
      <AoiListSection
        savedAois={savedAois}
        isLoadingAois={isLoadingAois}
        isModalOpen={isModalOpen}
        editingAoi={editingAoi}
        onFocusAoi={handleFocusAoi}
        onEditAoi={handleStartEdit}
        onDeleteAoi={(item) => void handleDeleteAoi(item)}
        onAnalyzeAoi={onAnalyzeAoi}
      />

      {/* Create & Edit AOI Modal Dialog */}
      <AoiModal {...modalProps} />
    </div>
  );
};
