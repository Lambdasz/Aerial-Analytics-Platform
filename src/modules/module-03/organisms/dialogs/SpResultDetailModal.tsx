import React, { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import {
  Button,
  Callout,
  Dialog,
  DialogBody,
  DialogFooter,
  Icon,
  Spinner,
} from "@blueprintjs/core";
import type { LayerPayload, SpatialResult } from "../../types/map";
import type { SpatialResultSummary } from "../../types/spatialResult";
import { getCachedStorageRoot, subscribeStorageRoot } from "../../lib/fieldResolution";
import { isValidHexColor } from "../../lib/fieldValidation";
import {
  computeLayerSpatialBounds,
  extractLayerContext,
  extractLayerMetrics,
  hasMeaningfulFeatureProperties,
  resolveDetailFields,
  resolveDetailImageUrl,
} from "../../lib/spResultDetail";
import { SpResultFeaturesTable } from "../../molecules/SpResultFeaturesTable";
import { useI18n } from "../../../../lib/i18n";

interface SpResultDetailModalProps {
  isOpen: boolean;
  item: SpatialResultSummary | null;
  initialFeatureIndex?: number;
  onClose: () => void;
  onLoadDetail: (layerId: string) => Promise<LayerPayload>;
  onFocusMap?: (detail: LayerPayload) => void;
  onFocusFeature?: (feature: SpatialResult) => void;
  onEdit?: (item: SpatialResultSummary) => void;
}

interface LoadedDetailState {
  layerId: string;
  detail: LayerPayload | null;
  error: boolean;
}

export const SpResultDetailModal: React.FC<SpResultDetailModalProps> = ({
  isOpen,
  item,
  initialFeatureIndex = 0,
  onClose,
  onLoadDetail,
  onFocusMap,
  onFocusFeature,
  onEdit,
}) => {
  const { t, locale, formatDateTime } = useI18n();
  const storageRoot = useSyncExternalStore(subscribeStorageRoot, getCachedStorageRoot);

  const [loaded, setLoaded] = useState<LoadedDetailState | null>(null);
  const [selectedFeatureIndex, setSelectedFeatureIndex] = useState<number>(initialFeatureIndex);
  const [includeHiddenFields, setIncludeHiddenFields] = useState<boolean>(false);
  const [failedImageUrl, setFailedImageUrl] = useState<string | null>(null);

  const activeLayerId = isOpen && item ? item.id : null;

  useEffect(() => {
    if (!activeLayerId) return;
    // Technical reason for mutable `let`: React useEffect cleanup must cancel state updates
    // from Tauri invoke() Promises when the modal closes or switches layers (invoke does not support AbortSignal).
    let cancelled = false;

    onLoadDetail(activeLayerId)
      .then((payload) => {
        if (cancelled) return;
        const maxIdx = Math.max(0, (payload.spatial_results?.length ?? 1) - 1);
        const clampedIndex = Math.min(Math.max(0, initialFeatureIndex), maxIdx);
        setLoaded({ layerId: activeLayerId, detail: payload, error: false });
        setSelectedFeatureIndex(clampedIndex);
        setIncludeHiddenFields(false);
        setFailedImageUrl(null);
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        console.error("Gagal memuat detail spatial result:", err);
        setLoaded({ layerId: activeLayerId, detail: null, error: true });
      });

    return () => {
      cancelled = true;
    };
  }, [activeLayerId, initialFeatureIndex, onLoadDetail]);

  const isLoading = Boolean(activeLayerId && loaded?.layerId !== activeLayerId);
  const detail = activeLayerId && loaded?.layerId === activeLayerId ? loaded.detail : null;
  const hasLoadError = Boolean(activeLayerId && loaded?.layerId === activeLayerId && loaded.error);

  const context = useMemo(() => (detail ? extractLayerContext(detail) : null), [detail]);
  const metrics = useMemo(() => {
    void locale;
    return detail ? extractLayerMetrics(detail) : [];
  }, [detail, locale]);

  const showAttributes = useMemo(
    () => (detail ? hasMeaningfulFeatureProperties(detail) : false),
    [detail],
  );

  const resolvedFieldsInfo = useMemo(() => {
    void locale;
    return detail
      ? resolveDetailFields(detail, includeHiddenFields)
      : { fields: [], hiddenCount: 0, allFieldsCount: 0 };
  }, [detail, includeHiddenFields, locale]);

  const spatialBounds = useMemo(
    () => (detail ? computeLayerSpatialBounds(detail) : null),
    [detail],
  );

  const activeFeature = useMemo(() => {
    if (!detail || !detail.spatial_results || detail.spatial_results.length === 0) return null;
    const idx = Math.min(Math.max(selectedFeatureIndex, 0), detail.spatial_results.length - 1);
    return detail.spatial_results[idx] ?? null;
  }, [detail, selectedFeatureIndex]);

  const resolvedImageUrl = useMemo(() => {
    if (!detail) return null;
    return resolveDetailImageUrl(detail, activeFeature, storageRoot);
  }, [detail, activeFeature, storageRoot]);

  const showImage = Boolean(resolvedImageUrl && failedImageUrl !== resolvedImageUrl);

  const geomLabel = useMemo(() => {
    const prefType = detail?.display_preference?.type;
    if (prefType === "point") return t("m03.geom.point");
    if (prefType === "polygon") return t("m03.geom.polygon");
    if (prefType === "line") return t("m03.geom.line");
    if (prefType === "image_overlay") return t("m03.sp.detail.geomOverlay");
    const g = item?.geom_type ?? "";
    if (g === "Point") return t("m03.geom.point");
    if (g === "Polygon") return t("m03.geom.polygon");
    if (g === "Line" || g === "LineString") return t("m03.geom.line");
    if (g === "ImageOverlay" || g === "Overlay") return t("m03.sp.detail.geomOverlay");
    return g || "-";
  }, [detail, item, t]);

  const rawDotColor =
    detail?.display_preference && "color" in detail.display_preference
      ? detail.display_preference.color
      : item?.display_color;
  const dotColor = rawDotColor && isValidHexColor(rawDotColor) ? rawDotColor : "#22c55e";

  const aoiDisplayName = context?.aoiName ?? item?.aoi_name ?? null;
  const executionId = context?.executionId ?? item?.plugin_execution_id ?? null;
  const updatedText = useMemo(() => {
    const raw = detail?.updated_at ?? item?.updated_at;
    if (!raw) return null;
    const parsed = new Date(raw);
    return Number.isNaN(parsed.getTime()) ? raw : formatDateTime(parsed);
  }, [detail, item, formatDateTime]);

  return (
    <Dialog
      isOpen={isOpen}
      onClose={onClose}
      title={t("m03.sp.detail.title")}
      style={{ width: "680px", maxWidth: "94vw" }}
      canOutsideClickClose
    >
      <DialogBody
        style={{
          padding: 0,
          display: "flex",
          flexDirection: "column",
          maxHeight: "78vh",
          overflow: "hidden",
        }}
      >
        {/* Sticky Header: stays pinned at the top while the content area scrolls */}
        {item && (
          <div
            style={{
              display: "flex",
              alignItems: "flex-start",
              justifyContent: "space-between",
              gap: "12px",
              padding: "16px 20px 14px 20px",
              borderBottom: "1px solid var(--border)",
              background: "var(--surface)",
              flexShrink: 0,
            }}
          >
            <div style={{ minWidth: 0, flex: 1 }}>
              <div style={{ display: "flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                <span
                  style={{
                    display: "inline-flex",
                    alignItems: "center",
                    gap: "5px",
                    background: "var(--surface-chip)",
                    color: "var(--text-body)",
                    fontSize: "11px",
                    fontWeight: 600,
                    padding: "2px 8px",
                    borderRadius: "999px",
                  }}
                >
                  <span
                    style={{
                      width: "7px",
                      height: "7px",
                      borderRadius: "50%",
                      background: dotColor,
                    }}
                  />
                  {geomLabel}
                </span>

                {aoiDisplayName && (
                  <span
                    style={{
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--accent-text)",
                      background: "var(--accent-tint)",
                      padding: "2px 8px",
                      borderRadius: "999px",
                    }}
                  >
                    {t("m03.sp.aoiBadge", { name: aoiDisplayName })}
                  </span>
                )}

                {item.has_manual_edits && (
                  <span
                    style={{
                      fontSize: "11px",
                      fontWeight: 600,
                      color: "var(--warning-text)",
                      background: "var(--warning-tint)",
                      padding: "2px 8px",
                      borderRadius: "999px",
                    }}
                  >
                    {t("m03.sp.edited")}
                  </span>
                )}
              </div>

              <h3
                style={{
                  margin: "8px 0 4px 0",
                  fontSize: "17px",
                  fontWeight: 700,
                  color: "var(--text)",
                  lineHeight: 1.3,
                  wordBreak: "break-word",
                }}
              >
                {detail?.layer_name || item.layer_name || item.id}
              </h3>

              <div
                style={{
                  display: "flex",
                  flexWrap: "wrap",
                  gap: "10px",
                  fontSize: "12px",
                  color: "var(--text-muted)",
                }}
              >
                <span>
                  {t("m03.sp.features", {
                    count: detail?.spatial_results.length ?? item.feature_count,
                  })}
                </span>
                {updatedText && (
                  <span>
                    • {t("m03.sp.detail.updatedAt")}: {updatedText}
                  </span>
                )}
              </div>
            </div>

            {/* Quick action buttons */}
            <div style={{ display: "flex", gap: "6px", flexShrink: 0 }}>
              {detail && onFocusMap && (
                <Button
                  icon="locate"
                  small
                  text={t("m03.sp.detail.focusMap")}
                  onClick={() => onFocusMap(detail)}
                />
              )}
              {onEdit && (
                <Button
                  icon="edit"
                  small
                  text={t("m03.sp.detail.editLayer")}
                  onClick={() => onEdit(item)}
                />
              )}
            </div>
          </div>
        )}

        {/* Separate scrollable content area below the header */}
        <div style={{ flex: 1, overflowY: "auto", padding: "16px 20px 18px 20px" }}>
          {isLoading ? (
            <div style={{ textAlign: "center", padding: "36px 0" }}>
              <Spinner size={26} />
              <div style={{ marginTop: "10px", fontSize: "12px", color: "var(--text-muted)" }}>
                {t("m03.sp.loadingDetail")}
              </div>
            </div>
          ) : hasLoadError || !detail ? (
            <Callout intent="danger" icon="error">
              {t("m03.sp.detail.loadError")}
            </Callout>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
              {/* 1. Conditional Image Preview (ZERO "No Image") */}
              {showImage && resolvedImageUrl && (
                <div
                  style={{
                    position: "relative",
                    borderRadius: "12px",
                    overflow: "hidden",
                    background: "var(--surface-inverse)",
                    border: "1px solid var(--border)",
                    boxShadow: "0 4px 12px rgba(15, 23, 42, 0.08)",
                  }}
                >
                  <img
                    src={resolvedImageUrl}
                    alt={detail.layer_name}
                    style={{
                      width: "100%",
                      maxHeight: "240px",
                      objectFit: "contain",
                      display: "block",
                      background: "var(--surface-inverse)",
                    }}
                    onError={() => setFailedImageUrl(resolvedImageUrl)}
                  />
                </div>
              )}

              {/* 2. Dynamic Analysis Metrics (sp_result.extra.metrics) */}
              {metrics.length > 0 && (
                <section>
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      marginBottom: "10px",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
                      <Icon icon="chart" size={14} color="var(--text-body)" />
                      <span
                        style={{
                          fontSize: "12px",
                          fontWeight: 700,
                          color: "var(--text-body)",
                          textTransform: "uppercase",
                          letterSpacing: "0.4px",
                        }}
                      >
                        {t("m03.sp.detail.metricsSection")}
                      </span>
                    </div>
                    <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                      {t("m03.sp.metricsBadge", { count: metrics.length })}
                    </span>
                  </div>

                  <div
                    style={{
                      display: "grid",
                      gridTemplateColumns: "repeat(auto-fill, minmax(175px, 1fr))",
                      gap: "10px",
                    }}
                  >
                    {metrics.map((metric) => (
                      <div
                        key={metric.key}
                        style={{
                          background: "var(--surface-muted)",
                          border: "1px solid var(--border)",
                          borderRadius: "10px",
                          padding: "10px 12px",
                          display: "flex",
                          flexDirection: "column",
                          gap: "4px",
                        }}
                      >
                        <span
                          style={{ fontSize: "11px", fontWeight: 600, color: "var(--text-muted)" }}
                        >
                          {metric.label}
                        </span>
                        <span
                          style={{
                            fontSize: "15px",
                            fontWeight: 700,
                            color: "var(--text)",
                            wordBreak: "break-word",
                          }}
                        >
                          {metric.formattedValue}
                        </span>
                        <span
                          style={{
                            fontSize: "10px",
                            fontFamily: "monospace",
                            color: "var(--text-subtle)",
                          }}
                        >
                          {metric.key}
                        </span>
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {/* 3. Feature Attributes (shown only if meaningful feature properties exist) */}
              {showAttributes && (
                <section>
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: "8px",
                      marginBottom: "10px",
                      flexWrap: "wrap",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
                      <Icon icon="th-list" size={14} color="var(--text-body)" />
                      <span
                        style={{
                          fontSize: "12px",
                          fontWeight: 700,
                          color: "var(--text-body)",
                          textTransform: "uppercase",
                          letterSpacing: "0.4px",
                        }}
                      >
                        {t("m03.sp.detail.attributesSection")}
                      </span>
                      <span
                        style={{
                          fontSize: "11px",
                          color: "var(--text-muted)",
                          background: "var(--surface-chip)",
                          padding: "1px 7px",
                          borderRadius: "999px",
                        }}
                      >
                        {t("m03.sp.detail.fieldsCount", {
                          count: resolvedFieldsInfo.fields.length,
                        })}
                      </span>
                    </div>

                    {resolvedFieldsInfo.hiddenCount > 0 && (
                      <Button
                        small
                        minimal
                        icon={includeHiddenFields ? "eye-off" : "eye-open"}
                        text={
                          includeHiddenFields
                            ? t("m03.sp.detail.hideHidden")
                            : t("m03.sp.detail.showHidden", {
                                count: resolvedFieldsInfo.hiddenCount,
                              })
                        }
                        onClick={() => setIncludeHiddenFields((prev) => !prev)}
                        style={{ fontSize: "11px" }}
                      />
                    )}
                  </div>

                  <SpResultFeaturesTable
                    features={detail.spatial_results}
                    fields={resolvedFieldsInfo.fields}
                    selectedIndex={selectedFeatureIndex}
                    onSelectIndex={setSelectedFeatureIndex}
                    onFocusFeature={onFocusFeature}
                  />
                </section>
              )}

              {/* Clean fallback if the layer has no image, metrics, or attributes */}
              {!showImage && metrics.length === 0 && !showAttributes && (
                <div
                  style={{
                    padding: "16px",
                    borderRadius: "10px",
                    background: "var(--surface-muted)",
                    border: "1px solid var(--border)",
                    color: "var(--text-muted)",
                    fontSize: "12px",
                    textAlign: "center",
                  }}
                >
                  {t("m03.sp.detail.emptySummary")}
                </div>
              )}

              {/* 4. Spatial Reference & Layer Identity Footer */}
              <section
                style={{
                  background: "var(--surface-muted)",
                  border: "1px solid var(--border)",
                  borderRadius: "10px",
                  padding: "10px 14px",
                  display: "flex",
                  flexDirection: "column",
                  gap: "6px",
                  fontSize: "11px",
                  color: "var(--text-body)",
                }}
              >
                <div
                  style={{
                    fontWeight: 700,
                    color: "var(--text-body)",
                    textTransform: "uppercase",
                    letterSpacing: "0.4px",
                    fontSize: "10px",
                  }}
                >
                  {t("m03.sp.detail.spatialInfo")}
                </div>

                {spatialBounds && (
                  <>
                    <div style={{ display: "flex", justifyContent: "space-between", gap: "12px" }}>
                      <span>{t("m03.sp.detail.centerCoords")}</span>
                      <span style={{ fontFamily: "monospace", color: "var(--text)" }}>
                        {spatialBounds.center[0].toFixed(6)}, {spatialBounds.center[1].toFixed(6)}
                      </span>
                    </div>
                    <div style={{ display: "flex", justifyContent: "space-between", gap: "12px" }}>
                      <span>{t("m03.sp.detail.bboxCoords")}</span>
                      <span style={{ fontFamily: "monospace", color: "var(--text)" }}>
                        [{spatialBounds.minLon.toFixed(5)}, {spatialBounds.minLat.toFixed(5)},{" "}
                        {spatialBounds.maxLon.toFixed(5)}, {spatialBounds.maxLat.toFixed(5)}]
                      </span>
                    </div>
                  </>
                )}

                <div style={{ display: "flex", justifyContent: "space-between", gap: "12px" }}>
                  <span>{t("m03.sp.info.layerId")}</span>
                  <span style={{ fontFamily: "monospace", color: "var(--text)" }}>
                    {detail.layer_id}
                  </span>
                </div>

                {executionId && (
                  <div style={{ display: "flex", justifyContent: "space-between", gap: "12px" }}>
                    <span>{t("m03.sp.detail.executionId")}</span>
                    <span style={{ fontFamily: "monospace", color: "var(--text)" }}>
                      {executionId}
                    </span>
                  </div>
                )}
              </section>
            </div>
          )}
        </div>
      </DialogBody>

      <DialogFooter actions={<Button text={t("common.close")} onClick={onClose} />} />
    </Dialog>
  );
};
