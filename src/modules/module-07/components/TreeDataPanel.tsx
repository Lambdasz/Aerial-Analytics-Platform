import React, { useMemo, useState } from "react";
import {
  Button,
  ButtonGroup,
  Callout,
  FormGroup,
  InputGroup,
  Intent,
  Slider,
  Tag,
} from "@blueprintjs/core";

import { useI18n } from "../../../lib/i18n";
import {
  computeDraftMetrics,
  formatDurationMs,
  hasUnitChange,
  validateEditableTree,
} from "../treeDetectionLogic";
import type {
  DensityUnit,
  EditableTreeDetection,
  ReviewDraftState,
  TreeDetectionRunDetail,
  TreeExportFormat,
} from "../types";

export interface TreeDataPanelProps {
  readonly detail: TreeDetectionRunDetail;
  readonly draft: ReviewDraftState;
  readonly selectedId: string | null;
  readonly isSaving: boolean;
  readonly isExporting: boolean;
  readonly saveBanner: { readonly intent: Intent; readonly message: string } | null;
  readonly onSelectTree: (detectionId: string) => void;
  readonly onUpdateTree: (
    detectionId: string,
    patch: Partial<Pick<EditableTreeDetection, "confidence" | "latitude" | "longitude" | "areaM2">>,
  ) => void;
  readonly onRemoveTree: (detectionId: string) => void;
  readonly onRestoreTree: (detectionId: string) => void;
  readonly onChangeDensityUnit: (unit: DensityUnit) => void;
  readonly onChangeReviewerId: (value: string) => void;
  readonly onChangeNote: (value: string) => void;
  readonly onResetDraft: () => void;
  readonly onSaveDraft: () => void;
  readonly onExport: (format: TreeExportFormat) => void;
}

interface NumericDraftFieldProps {
  readonly value: number;
  readonly step: number;
  readonly min?: number;
  readonly max?: number;
  readonly onCommit: (val: number) => void;
}

const NumericDraftField: React.FC<NumericDraftFieldProps> = ({
  value,
  step,
  min,
  max,
  onCommit,
}) => {
  const [draftText, setDraftText] = useState<string>("");
  const [focused, setFocused] = useState(false);

  const displayText = focused ? draftText : Number.isFinite(value) ? String(value) : "";

  return (
    <InputGroup
      small
      type="number"
      step={step}
      min={min}
      max={max}
      value={displayText}
      onFocus={() => {
        setDraftText(Number.isFinite(value) ? String(value) : "");
        setFocused(true);
      }}
      onBlur={() => setFocused(false)}
      onChange={(e) => {
        const raw = e.currentTarget.value;
        setDraftText(raw);
        if (raw.trim() === "" || raw === "-" || raw === "." || raw === "-.") {
          onCommit(Number.NaN);
          return;
        }
        const parsed = Number(raw);
        onCommit(Number.isFinite(parsed) ? parsed : Number.NaN);
      }}
    />
  );
};

export const TreeDataPanel: React.FC<TreeDataPanelProps> = ({
  detail,
  draft,
  selectedId,
  isSaving,
  isExporting,
  saveBanner,
  onSelectTree,
  onUpdateTree,
  onRemoveTree,
  onRestoreTree,
  onChangeDensityUnit,
  onChangeReviewerId,
  onChangeNote,
  onResetDraft,
  onSaveDraft,
  onExport,
}) => {
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  const [minConfidence, setMinConfidence] = useState(0);
  const [showRemoved, setShowRemoved] = useState(false);

  const areaM2 = detail.statistics.area_m2;
  const metrics = useMemo(() => computeDraftMetrics(draft, areaM2), [draft, areaM2]);
  const unitChanged = useMemo(() => hasUnitChange(detail, draft), [detail, draft]);
  const canSave = (metrics.hasUnsavedChanges || unitChanged) && draft.reviewerId.trim().length > 0;

  const selectedTree = useMemo(
    () => draft.items.find((item) => item.detectionId === selectedId) ?? null,
    [draft.items, selectedId],
  );
  const selectedErrors = selectedTree ? validateEditableTree(selectedTree) : {};

  const anyValidationErrors = useMemo(
    () =>
      draft.items.some(
        (item) => item.status !== "removed" && Object.keys(validateEditableTree(item)).length > 0,
      ),
    [draft.items],
  );

  const filteredItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    return draft.items.filter((item) => {
      if (!showRemoved && item.status === "removed") return false;
      if (item.status !== "removed" && item.confidence < minConfidence) return false;
      if (!q) return true;
      return (
        item.detectionId.toLowerCase().includes(q) ||
        item.origin.includes(q) ||
        item.status.includes(q)
      );
    });
  }, [draft.items, minConfidence, search, showRemoved]);

  const { summary, metadata, statistics } = detail;
  const timings = metadata.timings;
  const stageTotal = Math.max(
    timings.preprocess_time_ms +
      timings.model_load_time_ms +
      timings.inference_time_ms +
      timings.postprocess_time_ms,
    1,
  );
  const pct = (ms: number) => `${Math.max(2, Math.round((ms / stageTotal) * 100))}%`;
  const isGpu = metadata.device.toLowerCase() === "cuda";

  return (
    <aside className="m7-left-panel" aria-label={t("m07.panel.ariaLabel")}>
      <div className="m7-left-scroll">
        {saveBanner && (
          <Callout intent={saveBanner.intent} className="m7-banner">
            {saveBanner.message}
          </Callout>
        )}

        <section className="m7-section">
          <div className="m7-section-head">
            <h2 className="m7-section-title">{t("m07.panel.telemetryTitle")}</h2>
            <Tag
              minimal
              round
              intent={
                summary.executionStatus === "success"
                  ? Intent.SUCCESS
                  : summary.executionStatus === "warning"
                    ? Intent.WARNING
                    : Intent.DANGER
              }
            >
              {summary.executionStatus === "success"
                ? t("m07.panel.statusSuccess")
                : summary.executionStatus === "warning"
                  ? t("m07.panel.statusWarning")
                  : t("m07.panel.statusFailure")}
            </Tag>
          </div>

          <div className="m7-telemetry-meta">
            <div className="m7-meta-row">
              <span>{t("m07.panel.module")}</span>
              <strong>
                {t("m07.page.title")} ({metadata.model_name})
              </strong>
            </div>
            <div className="m7-meta-row">
              <span>{t("m07.panel.executionDevice")}</span>
              <div className="m7-inline-tags">
                <Tag minimal intent={isGpu ? Intent.SUCCESS : Intent.WARNING}>
                  {isGpu ? `GPU · ${metadata.device_name || "CUDA"}` : t("m07.panel.cpuFallback")}
                </Tag>
                {metadata.mixed_precision && (
                  <Tag minimal intent={Intent.PRIMARY}>
                    {t("m07.panel.fp16Amp")}
                  </Tag>
                )}
              </div>
            </div>
            <div className="m7-meta-row">
              <span>{t("m07.panel.modelCache")}</span>
              <Tag minimal intent={metadata.cache_hit ? Intent.SUCCESS : Intent.PRIMARY}>
                {metadata.cache_hit ? t("m07.panel.cacheHit") : t("m07.panel.firstRunDownloaded")}
              </Tag>
            </div>
            {metadata.fallback_reason && (
              <div className="m7-fallback-note">{metadata.fallback_reason}</div>
            )}
          </div>

          <div className="m7-timing-block">
            <div className="m7-timing-total">
              <span>{t("m07.panel.totalDuration")}</span>
              <strong className="m7-mono">{formatDurationMs(summary.totalTimeMs)}</strong>
            </div>
            <div className="m7-timing-bar" aria-label={t("m07.panel.stageBreakdownAria")}>
              <div
                className="m7-timing-seg m7-timing-seg--pre"
                style={{ width: pct(timings.preprocess_time_ms) }}
                title={`${t("m07.panel.stagePreprocess")}: ${formatDurationMs(timings.preprocess_time_ms)}`}
              />
              <div
                className="m7-timing-seg m7-timing-seg--load"
                style={{ width: pct(timings.model_load_time_ms) }}
                title={`${t("m07.panel.stageModelLoad")}: ${formatDurationMs(timings.model_load_time_ms)}`}
              />
              <div
                className="m7-timing-seg m7-timing-seg--inf"
                style={{ width: pct(timings.inference_time_ms) }}
                title={`${t("m07.panel.stageInference")}: ${formatDurationMs(timings.inference_time_ms)}`}
              />
              <div
                className="m7-timing-seg m7-timing-seg--post"
                style={{ width: pct(timings.postprocess_time_ms) }}
                title={`${t("m07.panel.stagePostprocess")}: ${formatDurationMs(timings.postprocess_time_ms)}`}
              />
            </div>
            <div className="m7-timing-grid">
              <div>
                <span className="m7-dot m7-timing-seg--pre" />
                {t("m07.panel.stagePreprocess")}
                <strong className="m7-mono">{formatDurationMs(timings.preprocess_time_ms)}</strong>
              </div>
              <div>
                <span className="m7-dot m7-timing-seg--load" />
                {t("m07.panel.stageModelLoad")}
                <strong className="m7-mono">{formatDurationMs(timings.model_load_time_ms)}</strong>
              </div>
              <div>
                <span className="m7-dot m7-timing-seg--inf" />
                {t("m07.panel.stageInference")}
                <strong className="m7-mono">{formatDurationMs(timings.inference_time_ms)}</strong>
              </div>
              <div>
                <span className="m7-dot m7-timing-seg--post" />
                {t("m07.panel.stagePostprocess")}
                <strong className="m7-mono">{formatDurationMs(timings.postprocess_time_ms)}</strong>
              </div>
            </div>
          </div>
        </section>

        <section className="m7-section">
          <div className="m7-section-head">
            <h2 className="m7-section-title">{t("m07.metrics.title")}</h2>
            <ButtonGroup minimal>
              <Button
                small
                active={draft.densityUnit === "per_ha"}
                text={t("m07.metrics.unitPerHa")}
                onClick={() => onChangeDensityUnit("per_ha")}
              />
              <Button
                small
                active={draft.densityUnit === "per_m2"}
                text={t("m07.metrics.unitPerM2")}
                onClick={() => onChangeDensityUnit("per_m2")}
              />
            </ButtonGroup>
          </div>

          <div className="m7-kpi-grid">
            <div className="m7-kpi-card m7-kpi-card--accent">
              <span className="m7-kpi-label">{t("m07.metrics.detectedTrees")}</span>
              <span className="m7-kpi-value m7-mono">{metrics.activeCount}</span>
              <span className="m7-kpi-sub">
                {metrics.manualTotal > 0
                  ? t("m07.metrics.manualCount", { count: metrics.manualTotal })
                  : t("m07.metrics.allModelCrowns")}
              </span>
            </div>
            <div className="m7-kpi-card m7-kpi-card--accent">
              <span className="m7-kpi-label">{t("m07.metrics.treeDensity")}</span>
              <span className="m7-kpi-value m7-mono">
                {metrics.activeDensity !== null
                  ? draft.densityUnit === "per_ha"
                    ? metrics.activeDensity.toFixed(2)
                    : metrics.activeDensity.toFixed(5)
                  : "—"}
              </span>
              <span className="m7-kpi-sub">
                {draft.densityUnit === "per_ha"
                  ? t("m07.metrics.unitPerHa")
                  : t("m07.metrics.unitPerM2")}
              </span>
            </div>
            <div className="m7-kpi-card">
              <span className="m7-kpi-label">{t("m07.metrics.analysisArea")}</span>
              <span className="m7-kpi-value m7-mono">{areaM2.toFixed(1)} m²</span>
              <span className="m7-kpi-sub">{(areaM2 / 10_000).toFixed(4)} ha</span>
            </div>
            <div className="m7-kpi-card">
              <span className="m7-kpi-label">{t("m07.metrics.avgConfidence")}</span>
              <span className="m7-kpi-value m7-mono">
                {(metrics.avgConfidence * 100).toFixed(1)}%
              </span>
              <span className="m7-kpi-sub">
                {t("m07.metrics.threshold", { pct: Math.round(statistics.threshold_used * 100) })}
              </span>
            </div>
          </div>

          <div className="m7-secondary-metrics">
            <span>
              {t("m07.metrics.lowConfFiltered")}{" "}
              <strong className="m7-mono">{statistics.removed_low_confidence}</strong>
            </span>
            <span>
              {t("m07.metrics.outsideAoi")}{" "}
              <strong className="m7-mono">{statistics.trees_outside_area}</strong>
            </span>
            {detail.review && (
              <span>
                {t("m07.metrics.lastReviewedBy")} <strong>{detail.review.reviewerId}</strong>
              </span>
            )}
          </div>
        </section>

        {selectedTree && (
          <section className="m7-section m7-editor-section">
            <div className="m7-section-head">
              <h2 className="m7-section-title">{t("m07.editor.title")}</h2>
              <div className="m7-inline-tags">
                <Tag
                  minimal
                  intent={
                    selectedTree.status === "removed"
                      ? Intent.DANGER
                      : selectedTree.origin === "manual"
                        ? Intent.PRIMARY
                        : Intent.SUCCESS
                  }
                >
                  {selectedTree.status === "removed"
                    ? t("m07.editor.markedRemoval")
                    : selectedTree.origin === "manual"
                      ? t("m07.editor.manual")
                      : t("m07.editor.model")}
                </Tag>
                {selectedTree.status === "removed" ? (
                  <Button
                    small
                    intent={Intent.SUCCESS}
                    icon="undo"
                    text={t("m07.editor.restore")}
                    onClick={() => onRestoreTree(selectedTree.detectionId)}
                  />
                ) : (
                  <Button
                    small
                    intent={Intent.DANGER}
                    minimal
                    icon="trash"
                    text={t("m07.editor.remove")}
                    onClick={() => onRemoveTree(selectedTree.detectionId)}
                  />
                )}
              </div>
            </div>

            <div className="m7-selected-id m7-mono">{selectedTree.detectionId}</div>

            {selectedTree.status !== "removed" && (
              <div className="m7-edit-grid">
                <FormGroup
                  label={t("m07.editor.confidence")}
                  intent={selectedErrors.confidence ? Intent.DANGER : Intent.NONE}
                  helperText={selectedErrors.confidence}
                  className="m7-field"
                >
                  <NumericDraftField
                    key={`${selectedTree.detectionId}:conf`}
                    value={selectedTree.confidence}
                    step={0.01}
                    min={0}
                    max={1}
                    onCommit={(val) => onUpdateTree(selectedTree.detectionId, { confidence: val })}
                  />
                </FormGroup>

                <FormGroup
                  label={t("m07.editor.crownArea")}
                  intent={selectedErrors.areaM2 ? Intent.DANGER : Intent.NONE}
                  helperText={selectedErrors.areaM2}
                  className="m7-field"
                >
                  <NumericDraftField
                    key={`${selectedTree.detectionId}:area`}
                    value={selectedTree.areaM2}
                    step={0.5}
                    min={0.1}
                    onCommit={(val) => onUpdateTree(selectedTree.detectionId, { areaM2: val })}
                  />
                </FormGroup>

                <FormGroup
                  label={t("m07.editor.latitude")}
                  intent={selectedErrors.latitude ? Intent.DANGER : Intent.NONE}
                  helperText={selectedErrors.latitude}
                  className="m7-field"
                >
                  <NumericDraftField
                    key={`${selectedTree.detectionId}:lat`}
                    value={selectedTree.latitude}
                    step={0.00001}
                    onCommit={(val) => onUpdateTree(selectedTree.detectionId, { latitude: val })}
                  />
                </FormGroup>

                <FormGroup
                  label={t("m07.editor.longitude")}
                  intent={selectedErrors.longitude ? Intent.DANGER : Intent.NONE}
                  helperText={selectedErrors.longitude}
                  className="m7-field"
                >
                  <NumericDraftField
                    key={`${selectedTree.detectionId}:lon`}
                    value={selectedTree.longitude}
                    step={0.00001}
                    onCommit={(val) => onUpdateTree(selectedTree.detectionId, { longitude: val })}
                  />
                </FormGroup>
              </div>
            )}
          </section>
        )}

        <section className="m7-section">
          <div className="m7-section-head">
            <h2 className="m7-section-title">
              {t("m07.list.title", { count: filteredItems.length })}
            </h2>
            {metrics.removedCount > 0 && (
              <Button
                small
                minimal
                text={
                  showRemoved
                    ? t("m07.list.hideRemoved", { count: metrics.removedCount })
                    : t("m07.list.showRemoved", { count: metrics.removedCount })
                }
                onClick={() => setShowRemoved((v) => !v)}
              />
            )}
          </div>

          <div className="m7-list-filters">
            <InputGroup
              small
              leftIcon="search"
              placeholder={t("m07.list.filterPlaceholder")}
              value={search}
              onChange={(e) => setSearch(e.currentTarget.value)}
            />
            <div className="m7-conf-filter">
              <span>{t("m07.list.minConfidence", { pct: Math.round(minConfidence * 100) })}</span>
              <Slider
                min={0}
                max={1}
                stepSize={0.05}
                labelRenderer={false}
                value={minConfidence}
                onChange={setMinConfidence}
              />
            </div>
          </div>

          <div className="m7-detection-list" role="listbox" aria-label={t("m07.list.ariaLabel")}>
            {filteredItems.length === 0 ? (
              <div className="m7-empty-list">{t("m07.list.empty")}</div>
            ) : (
              filteredItems.map((item) => {
                const isSelected = item.detectionId === selectedId;
                return (
                  <button
                    key={item.detectionId}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    className={`m7-detection-row${isSelected ? " m7-detection-row--selected" : ""}${
                      item.status === "removed" ? " m7-detection-row--removed" : ""
                    }`}
                    onClick={() => onSelectTree(item.detectionId)}
                  >
                    <div className="m7-row-main">
                      <span className="m7-row-id m7-mono">{item.detectionId}</span>
                      <span className="m7-row-coords m7-mono">
                        {item.latitude.toFixed(5)}, {item.longitude.toFixed(5)}
                      </span>
                    </div>
                    <div className="m7-row-right">
                      <span className="m7-mono m7-row-conf">
                        {(item.confidence * 100).toFixed(0)}%
                      </span>
                      <span className="m7-mono m7-row-area">{item.areaM2.toFixed(1)} m²</span>
                      {item.status !== "original" && (
                        <Tag
                          minimal
                          round
                          intent={
                            item.status === "removed"
                              ? Intent.DANGER
                              : item.status === "added"
                                ? Intent.PRIMARY
                                : Intent.WARNING
                          }
                        >
                          {item.status === "removed"
                            ? t("m07.list.statusRemoved")
                            : item.status === "added"
                              ? t("m07.list.statusAdded")
                              : t("m07.list.statusEdited")}
                        </Tag>
                      )}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </section>
      </div>

      <footer className="m7-review-footer">
        <div className="m7-reviewer-inputs">
          <InputGroup
            small
            leftIcon="person"
            placeholder={t("m07.footer.reviewerPlaceholder")}
            value={draft.reviewerId}
            onChange={(e) => onChangeReviewerId(e.currentTarget.value)}
            aria-label={t("m07.footer.reviewerAria")}
          />
          <InputGroup
            small
            leftIcon="annotation"
            placeholder={t("m07.footer.notePlaceholder")}
            value={draft.note}
            onChange={(e) => onChangeNote(e.currentTarget.value)}
            aria-label={t("m07.footer.noteAria")}
          />
        </div>

        {(metrics.hasUnsavedChanges || unitChanged) && (
          <div className="m7-dirty-summary">
            {t("m07.footer.unsavedSummary", {
              added: metrics.addedCount,
              edited: metrics.editedCount,
              removed: metrics.removedCount,
            })}
            {unitChanged ? ` · ${t("m07.footer.unitChanged", { unit: draft.densityUnit })}` : ""}
          </div>
        )}

        <div className="m7-footer-actions">
          <Button
            small
            text={t("m07.footer.resetChanges")}
            icon="reset"
            disabled={(!metrics.hasUnsavedChanges && !unitChanged) || isSaving}
            onClick={onResetDraft}
          />
          <Button
            small
            intent={Intent.SUCCESS}
            icon="floppy-disk"
            text={t("m07.footer.saveChanges")}
            loading={isSaving}
            disabled={!canSave || anyValidationErrors}
            onClick={onSaveDraft}
          />
        </div>

        <div className="m7-export-row">
          <span className="m7-export-label">{t("m07.footer.export")}</span>
          <ButtonGroup minimal>
            <Button
              small
              icon="export"
              text="GeoJSON"
              disabled={isExporting || !detail.summary.pluginOutputPath}
              onClick={() => onExport("geojson")}
            />
            <Button
              small
              icon="document"
              text="JSON"
              disabled={isExporting || !detail.summary.pluginOutputPath}
              onClick={() => onExport("json")}
            />
            <Button
              small
              icon="th"
              text="CSV"
              disabled={isExporting || !detail.summary.pluginOutputPath}
              onClick={() => onExport("csv")}
            />
          </ButtonGroup>
        </div>
      </footer>
    </aside>
  );
};
