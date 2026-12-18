import React, { useState, useEffect, useCallback, useMemo, useRef } from "react";
import * as L from "leaflet";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import { Button, Icon, Spinner, NonIdealState } from "@blueprintjs/core";
import type { LayerPayload, SpatialResult } from "../types/map";
import type {
  DeleteSpatialResultSummary,
  SpatialResultSummary,
  UpdateSpatialResultPayload,
} from "../types/spatialResult";
import {
  countSpatialResultDependents,
  deleteSavedSpatialResult,
  getSavedSpatialResult,
  getSavedSpatialResultsSummary,
  updateSavedSpatialResult,
} from "../services/api";
import { computeFeatureFocusTarget, computeLayerSpatialBounds } from "../lib/spResultDetail";
import { filterSpatialResultsForProject, matchesActiveProject } from "../lib/spResultScope";
import { SpResultCardItem } from "../molecules/SpResultCardItem";
import { EditSpResultModal } from "./dialogs/EditSpResultModal";
import { DeleteSpResultAlert } from "./dialogs/DeleteSpResultAlert";
import { SpResultDetailModal } from "./dialogs/SpResultDetailModal";
import { showToast } from "../lib/toaster";
import { translate, useI18n } from "../../../lib/i18n";
import { localizeError } from "../../../lib/i18n/errors";

interface SpResultListPanelProps {
  map?: L.Map | null;
  activeProjectId?: string | null;
}

export const SpResultListPanel: React.FC<SpResultListPanelProps> = ({
  map,
  activeProjectId = null,
}) => {
  const { t } = useI18n();
  const [items, setItems] = useState<SpatialResultSummary[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [typeFilter, setTypeFilter] = useState<string>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);

  // Modal states
  const [detailItem, setDetailItem] = useState<SpatialResultSummary | null>(null);
  const [detailInitialFeatureIndex, setDetailInitialFeatureIndex] = useState<number>(0);
  const [editingItem, setEditingItem] = useState<SpatialResultSummary | null>(null);
  const [isSavingEdit, setIsSavingEdit] = useState<boolean>(false);
  const itemsRef = useRef<SpatialResultSummary[]>([]);

  useEffect(() => {
    itemsRef.current = items;
  }, [items]);

  const [deletingItem, setDeletingItem] = useState<SpatialResultSummary | null>(null);
  const [deleteDependents, setDeleteDependents] = useState<DeleteSpatialResultSummary | null>(null);
  const [isLoadingDeleteCount, setIsLoadingDeleteCount] = useState<boolean>(false);
  const [isDeleting, setIsDeleting] = useState<boolean>(false);

  const [isProcessing, setIsProcessing] = useState<boolean>(false);

  const fetchItems = useCallback(() => {
    if (!activeProjectId) {
      setItems([]);
      setIsLoading(false);
      return;
    }
    setIsLoading(true);
    getSavedSpatialResultsSummary(activeProjectId)
      .then((data) => {
        setItems(filterSpatialResultsForProject(data || [], activeProjectId));
        setIsLoading(false);
      })
      .catch((err: unknown) => {
        console.error("Gagal memuat daftar hasil analisis:", err);
        void showToast(translate("m03.sp.loadFailed"), "danger");
        setIsLoading(false);
      });
  }, [activeProjectId]);

  const focusMapOnDetail = useCallback(
    (detail: LayerPayload) => {
      if (!map) return;
      const resolved = computeLayerSpatialBounds(detail);
      if (!resolved) return;

      if (resolved.minLat === resolved.maxLat && resolved.minLon === resolved.maxLon) {
        map.flyTo(resolved.center, 18, { duration: 1.2 });
        return;
      }

      const bounds = L.latLngBounds(resolved.leafletBounds);
      if (bounds.isValid()) {
        map.fitBounds(bounds, {
          padding: [50, 50],
          maxZoom: 18,
          animate: true,
          duration: 1.2,
        });
      }
    },
    [map],
  );

  const focusMapOnFeature = useCallback(
    (feature: SpatialResult) => {
      if (!map) return;
      const target = computeFeatureFocusTarget(feature);
      if (!target) return;

      if (target.bounds) {
        const bounds = L.latLngBounds(target.bounds);
        if (bounds.isValid()) {
          map.fitBounds(bounds, {
            padding: [60, 60],
            maxZoom: 19,
            animate: true,
            duration: 1.0,
          });
          return;
        }
      }
      map.flyTo(target.center, 19, { duration: 1.0 });
    },
    [map],
  );

  useEffect(() => {
    // Technical reason for mutable `let`: React useEffect cleanup must cancel state updates
    // from Tauri invoke()/listen() Promises when activeProjectId changes or on unmount.
    let cancelled = false;
    queueMicrotask(() => {
      if (!cancelled) {
        setDetailItem(null);
        setEditingItem(null);
        setDeletingItem(null);
        setSelectedId(null);
        fetchItems();
      }
    });

    const handleSaved = (event?: Event | { payload?: LayerPayload }) => {
      if (cancelled) return;
      const payload =
        event && "detail" in event
          ? (event as CustomEvent<LayerPayload>).detail
          : event && "payload" in event
            ? event.payload
            : undefined;
      if (payload && !matchesActiveProject(payload.project_id, activeProjectId)) {
        return;
      }
      fetchItems();
    };
    const handleDeleted = () => {
      if (!cancelled) fetchItems();
    };
    const handleSelectResult = (e: Event) => {
      const customEvent = e as CustomEvent<{ id?: string }>;
      if (customEvent.detail?.id) {
        const targetId = customEvent.detail.id;
        setSelectedId(targetId);
        setTimeout(() => {
          const el = document.getElementById(`sp-result-card-${targetId}`);
          if (el) {
            el.scrollIntoView({ behavior: "smooth", block: "center" });
          }
        }, 150);

        if (map) {
          getSavedSpatialResult(targetId)
            .then((detail) => {
              focusMapOnDetail(detail);
            })
            .catch((err) => {
              console.warn("Gagal mengarahkan peta ke hasil spasial:", err);
            });
        }
      }
    };

    const handleOpenDetailFromMap = (e: Event) => {
      const customEvent = e as CustomEvent<{ layerId?: string; featureIndex?: number }>;
      const layerId = customEvent.detail?.layerId;
      if (!layerId) return;

      const featureIndex =
        typeof customEvent.detail?.featureIndex === "number" && customEvent.detail.featureIndex >= 0
          ? customEvent.detail.featureIndex
          : 0;

      const matched = itemsRef.current.find((entry) => entry.id === layerId);
      const summary: SpatialResultSummary = matched ?? {
        id: layerId,
        layer_name: layerId,
        feature_count: 1,
        geom_type: "Polygon",
        display_color: "#22c55e",
        format_type: "sqlite",
        is_corrupted: false,
        has_manual_edits: false,
        concurrency_token: "",
      };

      setSelectedId(layerId);
      setDetailInitialFeatureIndex(featureIndex);
      setDetailItem(summary);
    };

    window.addEventListener("spatial_result:saved", handleSaved);
    window.addEventListener("spatial_result:deleted", handleDeleted);
    window.addEventListener("open-results-tab", handleSelectResult);
    window.addEventListener("open-sp-result-detail", handleOpenDetailFromMap);

    // Technical reason for mutable `let`: unlisten handles from Tauri listen() resolve asynchronously
    // but must be invoked synchronously inside the React useEffect cleanup function.
    let unlistenSaved: (() => void) | undefined;
    let unlistenDeleted: (() => void) | undefined;

    if (isTauri()) {
      void listen<LayerPayload>("spatial_result:saved", (event) => {
        handleSaved(event);
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenSaved = fn;
        }
      });

      void listen("spatial_result:deleted", () => {
        handleDeleted();
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenDeleted = fn;
        }
      });
    }

    return () => {
      cancelled = true;
      window.removeEventListener("spatial_result:saved", handleSaved);
      window.removeEventListener("spatial_result:deleted", handleDeleted);
      window.removeEventListener("open-results-tab", handleSelectResult);
      window.removeEventListener("open-sp-result-detail", handleOpenDetailFromMap);
      unlistenSaved?.();
      unlistenDeleted?.();
    };
  }, [activeProjectId, fetchItems, focusMapOnDetail, map]);

  const filteredItems = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    return items.filter((item) => {
      const matchesSearch =
        query === "" ||
        item.layer_name.toLowerCase().includes(query) ||
        item.id.toLowerCase().includes(query) ||
        Boolean(item.aoi_name && item.aoi_name.toLowerCase().includes(query));

      const matchesType =
        typeFilter === "all" || item.geom_type.toLowerCase() === typeFilter.toLowerCase();

      return matchesSearch && matchesType;
    });
  }, [items, searchQuery, typeFilter]);

  const handleFocus = async (item: SpatialResultSummary) => {
    setSelectedId(item.id);
    if (!map) return;

    try {
      setIsProcessing(true);
      const detail = await getSavedSpatialResult(item.id);
      focusMapOnDetail(detail);
    } catch (err: unknown) {
      console.warn("Gagal mengambil geometri hasil untuk fokus:", err);
    } finally {
      setIsProcessing(false);
    }
  };

  const handleSaveEdit = async (payload: UpdateSpatialResultPayload) => {
    setIsSavingEdit(true);
    try {
      const res = await updateSavedSpatialResult(payload);
      void showToast(translate("m03.sp.updated", { name: res.layer_name }), "success");
      window.dispatchEvent(
        new CustomEvent("spatial_result:saved", {
          detail: res,
        }),
      );
      fetchItems();
      setEditingItem(null);
    } finally {
      setIsSavingEdit(false);
    }
  };

  const handleDeleteClick = (target: SpatialResultSummary) => {
    setDeletingItem(target);
    if (!target.is_corrupted) {
      setIsLoadingDeleteCount(true);
      countSpatialResultDependents(target.id)
        .then((res) => {
          setDeleteDependents(res);
        })
        .catch(() => {
          setDeleteDependents({
            id: target.id,
            deleted_from_disk: true,
            layers_removed: 1,
            feature_count: target.feature_count,
            photos_count: 0,
          });
        })
        .finally(() => {
          setIsLoadingDeleteCount(false);
        });
    } else {
      setDeleteDependents(null);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deletingItem) return;
    setIsDeleting(true);
    const targetId = deletingItem.id;
    const targetName = deletingItem.layer_name;

    try {
      await deleteSavedSpatialResult(targetId);
      window.dispatchEvent(
        new CustomEvent("spatial_result:deleted", {
          detail: { id: targetId },
        }),
      );
      void showToast(translate("m03.sp.deleted", { name: targetName }), "success");
      setItems((prev) => prev.filter((i) => i.id !== targetId));
      if (selectedId === targetId) {
        setSelectedId(null);
      }
      setDeletingItem(null);
    } catch (err: unknown) {
      const msg = localizeError(err);
      void showToast(translate("m03.sp.deleteFailed", { error: msg }), "danger");
    } finally {
      setIsDeleting(false);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%", gap: "12px" }}>
      {/* Header Info */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          paddingBottom: "8px",
          borderBottom: "1px solid var(--border)",
        }}
      >
        <span style={{ fontSize: "14px", fontWeight: 700, color: "var(--text)" }}>
          {t("m03.category.spatialResult")}
        </span>
        <span
          style={{
            fontSize: "11px",
            color: "var(--text-muted)",
            fontWeight: 500,
          }}
        >
          {t("m03.aoi.savedCount", { count: items.length })}
        </span>
      </div>

      {/* Search Input */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "8px",
          background: "var(--surface)",
          borderRadius: "12px",
          padding: "8px 12px",
          boxShadow: "0 2px 10px -2px rgba(0, 0, 0, 0.05), 0 1px 2px rgba(0, 0, 0, 0.03)",
        }}
      >
        <Icon icon="search" size={14} color="var(--text-subtle)" />
        <input
          type="text"
          placeholder={t("m03.sp.searchPlaceholder")}
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          style={{
            border: "none",
            outline: "none",
            background: "transparent",
            width: "100%",
            fontSize: "13px",
            color: "var(--text)",
          }}
        />
        {searchQuery ? (
          <Button
            icon="cross"
            minimal
            small
            style={{ color: "var(--text-subtle)" }}
            onClick={() => setSearchQuery("")}
          />
        ) : null}
      </div>

      {/* Geometry Type Category Filter */}
      <div
        style={{
          display: "flex",
          gap: "3px",
          background: "var(--surface-chip)",
          padding: "3px",
          borderRadius: "8px",
          marginBottom: "12px",
        }}
      >
        {[
          { id: "all", label: t("m01.picker.all") },
          { id: "polygon", label: t("m03.geom.polygon") },
          { id: "point", label: t("m03.geom.point") },
          { id: "linestring", label: t("m03.geom.line") },
        ].map((btn) => (
          <button
            key={btn.id}
            type="button"
            onClick={() => setTypeFilter(btn.id)}
            style={{
              flex: 1,
              textAlign: "center",
              padding: "5px 4px",
              borderRadius: "6px",
              fontSize: "11px",
              fontWeight: typeFilter === btn.id ? 600 : 500,
              color: typeFilter === btn.id ? "var(--text)" : "var(--text-muted)",
              background: typeFilter === btn.id ? "var(--surface)" : "transparent",
              boxShadow: typeFilter === btn.id ? "0 1px 3px rgba(0, 0, 0, 0.08)" : "none",
              border: "none",
              outline: "none",
              cursor: "pointer",
              transition: "all 0.15s ease",
              whiteSpace: "nowrap",
              userSelect: "none",
            }}
          >
            {btn.label}
          </button>
        ))}
      </div>

      {/* Content List */}
      <div style={{ flex: 1, overflowY: "auto" }}>
        {isLoading ? (
          <div style={{ textAlign: "center", padding: "40px 0" }}>
            <Spinner size={24} />
            <div style={{ marginTop: "10px", fontSize: "12px", color: "var(--text-subtle)" }}>
              {t("m03.sp.loading")}
            </div>
          </div>
        ) : filteredItems.length === 0 ? (
          <NonIdealState
            icon="polygon-filter"
            title={t("m03.sp.emptyTitle")}
            description={searchQuery ? t("m03.sp.emptySearch") : t("m03.sp.emptyNone")}
          />
        ) : (
          filteredItems.map((item) => (
            <SpResultCardItem
              key={item.id}
              item={item}
              isSelected={selectedId === item.id}
              isProcessing={isProcessing}
              onViewDetail={(target) => {
                setSelectedId(target.id);
                setDetailInitialFeatureIndex(0);
                setDetailItem(target);
              }}
              onFocus={(target) => {
                void handleFocus(target);
              }}
              onEdit={(target) => setEditingItem(target)}
              onDelete={handleDeleteClick}
            />
          ))
        )}
      </div>

      {/* Modals & Alerts */}
      <SpResultDetailModal
        isOpen={Boolean(detailItem)}
        item={detailItem}
        initialFeatureIndex={detailInitialFeatureIndex}
        onClose={() => setDetailItem(null)}
        onLoadDetail={getSavedSpatialResult}
        onFocusMap={map ? focusMapOnDetail : undefined}
        onFocusFeature={map ? focusMapOnFeature : undefined}
        onEdit={(target) => {
          setDetailItem(null);
          setEditingItem(target);
        }}
      />

      <EditSpResultModal
        isOpen={Boolean(editingItem)}
        item={editingItem}
        onClose={() => setEditingItem(null)}
        onSave={handleSaveEdit}
        onLoadDetail={getSavedSpatialResult}
        isSubmitting={isSavingEdit}
      />

      <DeleteSpResultAlert
        isOpen={Boolean(deletingItem)}
        item={deletingItem}
        dependents={deleteDependents}
        isLoadingCount={isLoadingDeleteCount}
        isDeleting={isDeleting}
        onClose={() => setDeletingItem(null)}
        onConfirm={() => {
          void handleConfirmDelete();
        }}
      />
    </div>
  );
};
