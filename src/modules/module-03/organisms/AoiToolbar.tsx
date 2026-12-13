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

export interface AoiToolbarProps {
  map: L.Map | null;
  /** Daftar AOI aktif ter-scope dari Single Source of Truth (`MapExplorer`). */
  savedAois: AoiFeature[];
  isLoadingAois?: boolean;
  /** Scope target `(projectId, sessionId)` untuk AOI baru yang digambar. */
  createScope?: EntityCreateScope;
  /** Label konteks sesi target untuk ditampilkan di header tab AOI. */
  createScopeLabel?: string | null;
  onAnalyzeAoi?: (aoi: AoiFeature, anchorRect?: DOMRect) => void;
}

/**
 * Toolbar header dan orkestrator pembuatan / modifikasi Area of Interest (AOI).
 * Mendelegasikan logika form modal ke useAoiModalWorkflow, banner interaktif ke
 * AoiInteractiveBanner, dan rendering daftar kartu ke AoiListSection.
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
          borderBottom: "1px solid rgba(16, 22, 26, 0.08)",
        }}
      >
        <div>
          <div style={{ fontSize: "14px", fontWeight: 700, color: "#0f172a" }}>
            {t("m03.aoi.title")}
          </div>
          {createScopeLabel && (
            <div style={{ fontSize: "10.5px", color: "#64748b", marginTop: "2px" }}>
              {createScopeLabel}
            </div>
          )}
        </div>
        <span style={{ fontSize: "11px", color: "#64748b", fontWeight: 500, flexShrink: 0 }}>
          {t("m03.aoi.savedCount", { count: savedAois.length })}
        </span>
      </div>

      {/* Tombol Utama Buat Batas Area (Membuka Modal) */}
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
          background: "#0f172a",
          color: "#ffffff",
          borderRadius: "12px",
          boxShadow: "0 2px 8px rgba(15, 23, 42, 0.12)",
          outline: "none",
        }}
      />

      {/* Banner Pemandu Interaktif saat Menggambar Baru atau Menggeser Verteks Poligon */}
      <AoiInteractiveBanner
        isDrawing={isDrawing}
        isModifyingPolygon={isModifyingPolygon}
        onCancelDrawing={handleCancelDrawing}
        onCancelModifyPolygon={handleCancelModifyPolygon}
        onFinishModifyPolygon={handleFinishModifyPolygon}
      />

      {/* Sub-Seksi Daftar AOI */}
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

      {/* Modal Dialog Buat & Edit AOI */}
      <AoiModal {...modalProps} />
    </div>
  );
};
