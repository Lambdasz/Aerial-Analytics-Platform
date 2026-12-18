import { useEffect, useState, type CSSProperties, type KeyboardEvent } from "react";
import { Button, Checkbox, Dialog, Icon, NonIdealState, Spinner } from "@blueprintjs/core";
import { open } from "@tauri-apps/plugin-dialog";

import { getSavedAois } from "../module-03/services/api";
import type { AoiFeature } from "../module-03/types/aoi";
import { AnalysePlotsDialog } from "./AnalysePlotsDialog";
import { PlotRankingCard } from "./PlotRankingCard";
import { PlotSummaryDialog } from "./PlotSummaryDialog";
import { RenamePlotDialog } from "./RenamePlotDialog";
import {
  errorMessage,
  humanizeIndicator,
  toggleAll,
  toggleMember,
  withMember,
} from "./plotAnalytics";
import {
  createPlotsFromAois,
  currentProjectId,
  deletePlot,
  formatArea,
  formatIndicator,
  formatPerimeter,
  importPlots,
  listPlotIndicators,
  listPlots,
  syncPlotsLayer,
  type PlotIndicator,
  type PlotRecord,
} from "./plotCommands";
import { translate, useI18n, type TFunction } from "../../lib/i18n";
import { Rich } from "../../lib/i18n/Rich";

/** Everything the tab shows, loaded together. */
interface PanelData {
  plots: PlotRecord[];
  indicators: PlotIndicator[];
  aois: AoiFeature[];
}

const fetchPanelData = (projectId: string | null): Promise<PanelData> =>
  Promise.all([
    listPlots(projectId),
    listPlotIndicators(null, projectId),
    getSavedAois().catch(() => [] as AoiFeature[]),
  ]).then(([plots, indicators, aois]) => ({ plots, indicators, aois }));

/** First two indicators of a plot, plus how many more the summary holds. */
const latestFor = (indicators: readonly PlotIndicator[], plotId: string, t: TFunction): string => {
  const rows = indicators.filter((row) => row.plotId === plotId);
  const extra = rows.length > 2 ? [t("m09.panel.more", { count: rows.length - 2 })] : [];
  return [
    ...rows
      .slice(0, 2)
      .map((row) => `${humanizeIndicator(row.indicator)}: ${formatIndicator(row)}`),
    ...extra,
  ].join(" · ");
};

const ACTIVATION_KEYS: ReadonlySet<string> = new Set(["Enter", " "]);

const geojsonFilters = () => [
  { name: translate("m09.panel.geojsonFilter"), extensions: ["geojson", "json"] },
];

const primaryButton = (enabled: boolean, color: string): CSSProperties => ({
  flex: 1,
  borderRadius: 10,
  background: enabled ? color : "var(--surface-chip)",
  color: enabled ? "var(--text-inverse)" : "var(--text-subtle)",
  fontWeight: 600,
  fontSize: 12,
  padding: "6px 12px",
  boxShadow: "none",
  outline: "none",
});

const secondaryButton = (enabled: boolean): CSSProperties => ({
  flex: 1,
  borderRadius: 10,
  background: "var(--surface)",
  color: enabled ? "var(--text)" : "var(--text-subtle)",
  fontWeight: 600,
  fontSize: 12,
  padding: "6px 12px",
  boxShadow: "0 1px 3px rgba(0,0,0,0.05)",
  outline: "none",
});

/**
 * Plots tab for the Map Explorer sidebar — the official Module 9 UI (KD-1).
 *
 * Turn saved AOIs into plots or import a GeoJSON file, rename plots, delete
 * them after confirmation, select all or some and run a plugin per plot from
 * an orthomosaic, compare/rank indicator values with summary statistics, open
 * a per-plot summary, publish the boundaries as a map layer, and refresh the
 * list. It replaces the former standalone Module 9 page (ISU-9.1). Pure
 * helpers live in `plotAnalytics.ts`.
 */
export function PlotAnalyticsPanel({
  activeProjectId = null,
}: {
  /** The Map Explorer's active project, preselected in the Analyse dialog (Issue #276). */
  activeProjectId?: string | null;
}) {
  const { t } = useI18n();
  const [plots, setPlots] = useState<PlotRecord[]>([]);
  const [indicators, setIndicators] = useState<PlotIndicator[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);

  const [isAoiOpen, setIsAoiOpen] = useState(false);
  const [savedAois, setSavedAois] = useState<AoiFeature[]>([]);
  const [checkedAois, setCheckedAois] = useState<Set<string>>(new Set());
  const [isAnalyseOpen, setIsAnalyseOpen] = useState(false);
  const [isImportingAois, setIsImportingAois] = useState(false);
  const [isImportingFile, setIsImportingFile] = useState(false);

  const [renameTarget, setRenameTarget] = useState<PlotRecord | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<PlotRecord | null>(null);
  const [summaryPlot, setSummaryPlot] = useState<PlotRecord | null>(null);

  // Success notices disappear on their own.
  useEffect(() => {
    const timer = notice ? setTimeout(() => setNotice(null), 4000) : undefined;
    return () => clearTimeout(timer);
  }, [notice]);

  const applyData = (data: PanelData) => {
    setPlots(data.plots);
    setIndicators(data.indicators);
    setSavedAois(data.aois);
  };

  const load = (): Promise<void> =>
    fetchPanelData(currentProjectId())
      .then((data) => {
        applyData(data);
        setError(null);
      })
      .catch((err) => setError(errorMessage(err)))
      .finally(() => setIsLoading(false));

  // Manual reload: plots, indicators and saved AOIs may change in other tabs.
  const reload = () => {
    setIsLoading(true);
    return load();
  };

  // Initial load from the app database; state updates happen in callbacks.
  useEffect(() => {
    const controller = new AbortController();
    fetchPanelData(currentProjectId())
      .then((data) => !controller.signal.aborted && applyData(data))
      .catch((err) => !controller.signal.aborted && setError(errorMessage(err)))
      .finally(() => !controller.signal.aborted && setIsLoading(false));
    return () => controller.abort();
  }, []);

  // Keeps the plot layer in Map Explorer (Hasil Analisis) in step with the plots.
  // A failed map update is reported but never undoes the change to the plots.
  const syncLayer = (createIfMissing: boolean) =>
    syncPlotsLayer(currentProjectId(), createIfMissing).catch((err) => {
      setError(translate("m09.panel.layerNotUpdated", { error: errorMessage(err) }));
      return null;
    });

  // After a change to the plots: reload the tab and update an existing layer.
  const refreshAfterChange = () => Promise.all([load(), syncLayer(false)]).then(() => undefined);

  // After an analysis the layer is published even if it did not exist yet, so
  // the new indicators show up in Map Explorer → Hasil Analisis right away.
  const refreshAfterAnalysis = (successfulPlots: number) =>
    Promise.all([load(), successfulPlots > 0 ? syncLayer(true) : Promise.resolve(null)]).then(
      ([, layer]) =>
        layer && setNotice(translate("m09.panel.layerUpdated", { name: layer.layer_name })),
    );

  // The picker opens with nothing checked: the user chooses which AOIs become plots.
  const openAoiPicker = () => {
    setIsAoiOpen(true);
    setCheckedAois(new Set());
    getSavedAois()
      .then(setSavedAois)
      .catch((err) => setError(errorMessage(err)));
  };

  const savedAoiIds = savedAois.map((aoi) => aoi.properties.aoi_id);
  const allAoisChecked = savedAoiIds.length > 0 && savedAoiIds.every((id) => checkedAois.has(id));

  const createFromAois = (
    aois: AoiFeature[] = savedAois.filter((aoi) => checkedAois.has(aoi.properties.aoi_id)),
  ) => {
    setIsImportingAois(true);
    return createPlotsFromAois(aois).then((failures) => {
      setIsImportingAois(false);
      setIsAoiOpen(false);
      setError((previous) => (failures.length > 0 ? failures.join("; ") : previous));
      return refreshAfterChange();
    });
  };

  // FR-9.1.2: invalid features are reported, the valid ones are still stored.
  const importFile = (path: string) => {
    setIsImportingFile(true);
    return importPlots(path, currentProjectId())
      .then((outcome) => {
        setSkipped(outcome.skipped);
        setNotice(translate("m09.panel.imported", { count: outcome.plots.length }));
        return refreshAfterChange();
      })
      .catch((err) => setError(errorMessage(err)))
      .finally(() => setIsImportingFile(false));
  };

  const importGeoJson = () => {
    setError(null);
    setSkipped([]);
    open({ multiple: false, directory: false, filters: geojsonFilters() })
      .then((chosen) => (typeof chosen === "string" ? importFile(chosen) : undefined))
      .catch((err) => setError(errorMessage(err)));
  };

  // Called from the confirmation dialog only: indicators of the plot go with it.
  const removePlot = (plot: PlotRecord) =>
    deletePlot(plot.id)
      .then(() => {
        setSelected((previous) => withMember(previous, plot.id, false));
        return refreshAfterChange();
      })
      .catch((err) => setError(errorMessage(err)))
      .finally(() => setDeleteTarget(null));

  const showOnMap = () =>
    syncPlotsLayer(currentProjectId(), true)
      .then(
        (layer) => layer && setNotice(translate("m09.panel.published", { name: layer.layer_name })),
      )
      .catch((err) => setError(errorMessage(err)));

  const toggleAoi = (aoiId: string) => setCheckedAois((previous) => toggleMember(previous, aoiId));

  const activateAoi = (event: KeyboardEvent, aoiId: string) => {
    event.preventDefault();
    toggleAoi(aoiId);
  };

  const selectedPlots = plots.filter((plot) => selected.has(plot.id));
  const linkedAoiIds = new Set(plots.map((plot) => plot.sourceAoiId).filter(Boolean));
  const pendingAois = savedAois.filter((aoi) => !linkedAoiIds.has(aoi.properties.aoi_id));
  const hasSelection = selectedPlots.length > 0;
  const allSelected = plots.length > 0 && selectedPlots.length === plots.length;

  const selectAll = (checked: boolean) =>
    setSelected(checked ? new Set(plots.map((plot) => plot.id)) : new Set<string>());

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      {/* Unified Page Header */}
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          paddingBottom: "8px",
          borderBottom: "1px solid var(--border)",
          marginBottom: "2px",
        }}
      >
        <span style={{ fontSize: "14px", fontWeight: 700, color: "var(--text)" }}>
          {t("m09.panel.title")}
        </span>
        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
          <span style={{ fontSize: "11px", color: "var(--text-muted)", fontWeight: 500 }}>
            {t("m09.panel.count", { count: plots.length })}
          </span>
          <Button
            minimal
            small
            icon="refresh"
            title={t("m09.panel.refresh")}
            loading={isLoading}
            onClick={() => void reload()}
            style={{ color: "var(--text-muted)", borderRadius: 6, outline: "none" }}
          />
        </div>
      </div>

      <div style={{ display: "flex", gap: 6 }}>
        <Button
          minimal
          small
          icon="selection"
          text={t("m09.panel.fromAoi")}
          onClick={openAoiPicker}
          style={primaryButton(true, "var(--surface-inverse)")}
        />
        <Button
          minimal
          small
          icon="import"
          text={t("m09.panel.importGeojson")}
          loading={isImportingFile}
          onClick={importGeoJson}
          style={secondaryButton(true)}
        />
      </div>
      <div style={{ display: "flex", gap: 6 }}>
        <Button
          minimal
          small
          icon="chart"
          text={t("m09.panel.analyse", { count: selectedPlots.length })}
          disabled={!hasSelection}
          onClick={() => setIsAnalyseOpen(true)}
          style={primaryButton(hasSelection, "var(--accent)")}
        />
        <Button
          minimal
          small
          icon="map"
          text={t("m09.panel.onMap")}
          disabled={plots.length === 0}
          onClick={() => void showOnMap()}
          style={secondaryButton(plots.length > 0)}
        />
      </div>

      {pendingAois.length > 0 && (
        <div
          style={{
            background: "var(--accent-tint)",
            border: "1px solid var(--accent-tint-strong)",
            borderRadius: 12,
            padding: "10px 14px",
            color: "var(--accent-text)",
            fontSize: 12,
            fontWeight: 500,
          }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6,
              fontWeight: 600,
              marginBottom: 4,
            }}
          >
            <Icon icon="info-sign" size={14} color="var(--accent-text)" />
            <span>{t("m09.panel.pendingAois", { count: pendingAois.length })}</span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 4 }}>
            <span style={{ flex: 1, fontSize: 11, color: "var(--accent-text)" }}>
              {t("m09.panel.pendingHint")}
            </span>
            <Button
              minimal
              small
              text={t("m09.panel.addAll")}
              loading={isImportingAois}
              onClick={() => void createFromAois(pendingAois)}
              style={{
                background: "var(--accent)",
                color: "var(--text-inverse)",
                borderRadius: 8,
                fontSize: 11,
                fontWeight: 600,
                padding: "4px 10px",
                outline: "none",
              }}
            />
          </div>
        </div>
      )}

      {error && (
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            background: "var(--danger-tint)",
            border: "1px solid var(--danger-border)",
            color: "var(--danger-text)",
            borderRadius: 12,
            padding: "8px 12px",
            fontSize: 12,
            fontWeight: 500,
            gap: 8,
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8, flex: 1 }}>
            <Icon icon="error" size={14} color="var(--danger-text)" />
            <span>{error}</span>
          </div>
          <Button
            minimal
            small
            icon="cross"
            onClick={() => setError(null)}
            style={{
              color: "var(--danger-text)",
              padding: 2,
              minWidth: 20,
              minHeight: 20,
              outline: "none",
            }}
          />
        </div>
      )}

      {skipped.length > 0 && (
        <div
          style={{
            background: "var(--warning-tint)",
            border: "1px solid var(--warning-border)",
            color: "var(--warning-text)",
            borderRadius: 12,
            padding: "8px 12px",
            fontSize: 12,
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 600 }}>
            <Icon icon="warning-sign" size={14} color="var(--warning-text)" />
            <span style={{ flex: 1 }}>{t("m09.panel.skipped", { count: skipped.length })}</span>
            <Button
              minimal
              small
              icon="cross"
              onClick={() => setSkipped([])}
              style={{
                color: "var(--warning-text)",
                padding: 2,
                minWidth: 20,
                minHeight: 20,
                outline: "none",
              }}
            />
          </div>
          <ul style={{ margin: "4px 0 0", paddingLeft: 18, fontSize: 11 }}>
            {skipped.map((reason) => (
              <li key={reason}>{reason}</li>
            ))}
          </ul>
        </div>
      )}

      {notice && (
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            background: "var(--success-tint)",
            border: "1px solid var(--success-border)",
            color: "var(--success-text)",
            borderRadius: 12,
            padding: "8px 12px",
            fontSize: 12,
            fontWeight: 500,
            gap: 8,
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8, flex: 1 }}>
            <Icon icon="tick-circle" size={14} color="var(--success-text)" />
            <span>{notice}</span>
          </div>
          <Button
            minimal
            small
            icon="cross"
            onClick={() => setNotice(null)}
            style={{
              color: "var(--success-text)",
              padding: 2,
              minWidth: 20,
              minHeight: 20,
              outline: "none",
            }}
          />
        </div>
      )}

      {isLoading && (
        <div style={{ padding: 24, textAlign: "center" }}>
          <Spinner size={24} />
        </div>
      )}

      {!isLoading && plots.length === 0 && (
        <NonIdealState
          icon="polygon-filter"
          title={t("m09.panel.emptyTitle")}
          description={t("m09.panel.emptyDescription")}
          action={
            <Button small icon="selection" text={t("m09.panel.fromAoi")} onClick={openAoiPicker} />
          }
        />
      )}

      {!isLoading && plots.length > 0 && (
        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <Checkbox
            checked={allSelected}
            indeterminate={hasSelection && !allSelected}
            label={t("m09.panel.selectAll")}
            onChange={(event) => selectAll(event.currentTarget.checked)}
            style={{ marginBottom: 0, paddingLeft: 42, fontSize: 12, color: "var(--text-muted)" }}
          />
          {plots.map((plot) => (
            <div
              key={plot.id}
              style={{
                background: "var(--surface)",
                border: "none",
                borderRadius: 16,
                padding: "14px 16px",
                boxShadow: "0 2px 12px -2px rgba(0, 0, 0, 0.05), 0 1px 3px rgba(0, 0, 0, 0.02)",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <Checkbox
                  checked={selected.has(plot.id)}
                  onChange={(event) => {
                    const checked = event.currentTarget.checked;
                    setSelected((previous) => withMember(previous, plot.id, checked));
                  }}
                  style={{ marginBottom: 0 }}
                />
                <div style={{ flex: 1, minWidth: 0 }}>
                  <button
                    type="button"
                    title={t("m09.panel.showSummary")}
                    onClick={() => setSummaryPlot(plot)}
                    style={{
                      display: "block",
                      maxWidth: "100%",
                      padding: 0,
                      border: "none",
                      background: "none",
                      cursor: "pointer",
                      textAlign: "left",
                      fontSize: 13,
                      fontWeight: 600,
                      color: "var(--text)",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {plot.name}
                  </button>
                  <div style={{ fontSize: 11, color: "var(--text-muted)", marginTop: 2 }}>
                    {formatArea(plot.areaM2, plot.areaHa)} · {formatPerimeter(plot.perimeterM)}
                  </div>
                </div>
                <Button
                  minimal
                  small
                  icon="document"
                  style={{ color: "var(--text-muted)", borderRadius: 6 }}
                  title={t("m09.panel.summary")}
                  onClick={() => setSummaryPlot(plot)}
                />
                <Button
                  minimal
                  small
                  icon="edit"
                  style={{ color: "var(--text-muted)", borderRadius: 6 }}
                  title={t("m09.rename.title")}
                  onClick={() => setRenameTarget(plot)}
                />
                <Button
                  minimal
                  small
                  icon="trash"
                  style={{
                    color: "var(--text-muted)",
                    borderRadius: 6,
                  }}
                  title={t("m09.panel.delete")}
                  onClick={() => setDeleteTarget(plot)}
                />
              </div>
              <div
                style={{
                  fontSize: 11,
                  color: "var(--text-muted)",
                  marginTop: 4,
                  paddingLeft: 24,
                }}
              >
                {latestFor(indicators, plot.id, t) || t("m09.panel.noIndicators")}
              </div>
            </div>
          ))}
        </div>
      )}

      <PlotRankingCard plots={plots} indicators={indicators} />

      <Dialog
        isOpen={isAoiOpen}
        onClose={() => setIsAoiOpen(false)}
        title={t("m09.panel.addFromAois")}
        style={{ width: 480, borderRadius: 16, background: "var(--surface)" }}
      >
        <div
          className="bp6-dialog-body"
          style={{ maxHeight: 380, overflowY: "auto", padding: "16px 20px" }}
        >
          {savedAois.length === 0 && (
            <div
              style={{
                background: "var(--surface-muted)",
                borderRadius: 12,
                padding: "14px 16px",
                fontSize: 12,
                color: "var(--text-muted)",
              }}
            >
              {t("m09.panel.noAois")}
            </div>
          )}
          {savedAois.length > 0 && (
            <div style={{ display: "flex", justifyContent: "flex-end", marginBottom: 8 }}>
              <Button
                small
                minimal
                text={allAoisChecked ? t("m09.panel.clearAois") : t("m09.panel.selectAll")}
                onClick={() => setCheckedAois((previous) => toggleAll(previous, savedAoiIds))}
                style={{
                  borderRadius: 8,
                  fontSize: 12,
                  fontWeight: 600,
                  color: "var(--text-body)",
                }}
              />
            </div>
          )}
          {savedAois.map((aoi) => {
            const aoiId = aoi.properties.aoi_id;
            const isChecked = checkedAois.has(aoiId);
            return (
              <div
                key={aoiId}
                role="button"
                tabIndex={0}
                onClick={() => toggleAoi(aoiId)}
                onKeyDown={(event) => ACTIVATION_KEYS.has(event.key) && activateAoi(event, aoiId)}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  background: isChecked ? "var(--surface-chip)" : "var(--surface-muted)",
                  borderRadius: 10,
                  padding: "10px 14px",
                  marginBottom: 6,
                  cursor: "pointer",
                  transition: "background 0.15s ease",
                  outline: "none",
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <Checkbox
                    checked={isChecked}
                    onClick={(e) => e.stopPropagation()}
                    onChange={(event) => {
                      const checked = event.currentTarget.checked;
                      setCheckedAois((previous) => withMember(previous, aoiId, checked));
                    }}
                    style={{ marginBottom: 0 }}
                  />
                  <span style={{ fontWeight: 600, color: "var(--text)", fontSize: 13 }}>
                    {aoi.properties.name}
                  </span>
                </div>
                <span style={{ fontSize: 12, color: "var(--text-muted)", fontWeight: 500 }}>
                  {aoi.properties.calculated_area_sq_m.toFixed(0)} m²
                </span>
              </div>
            );
          })}
        </div>
        <div className="bp6-dialog-footer">
          <div className="bp6-dialog-footer-actions">
            <Button
              minimal
              text={t("common.cancel")}
              onClick={() => setIsAoiOpen(false)}
              style={{
                borderRadius: 10,
                background: "var(--surface-chip)",
                color: "var(--text-body)",
                fontWeight: 600,
                padding: "7px 14px",
              }}
            />
            <Button
              minimal
              text={t("m09.panel.add", { count: checkedAois.size })}
              loading={isImportingAois}
              disabled={checkedAois.size === 0}
              onClick={() => void createFromAois()}
              style={{
                borderRadius: 10,
                background:
                  checkedAois.size === 0 ? "var(--surface-chip)" : "var(--surface-inverse)",
                color: checkedAois.size === 0 ? "var(--text-subtle)" : "var(--text-inverse)",
                fontWeight: 600,
                padding: "7px 16px",
              }}
            />
          </div>
        </div>
      </Dialog>

      <RenamePlotDialog
        key={renameTarget?.id ?? "none"}
        plot={renameTarget}
        onClose={() => setRenameTarget(null)}
        onRenamed={() => {
          setRenameTarget(null);
          void refreshAfterChange();
        }}
      />

      <Dialog
        isOpen={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        title={t("m09.panel.delete")}
        style={{ width: 420, borderRadius: 16, background: "var(--surface)" }}
      >
        <div className="bp6-dialog-body" style={{ padding: "16px 20px", fontSize: 13 }}>
          <Rich
            text={t("m09.panel.deleteConfirm")}
            values={{ name: <strong>{deleteTarget?.name}</strong> }}
          />
        </div>
        <div className="bp6-dialog-footer">
          <div className="bp6-dialog-footer-actions">
            <Button
              minimal
              text={t("common.cancel")}
              onClick={() => setDeleteTarget(null)}
              style={{
                borderRadius: 10,
                background: "var(--surface-chip)",
                color: "var(--text-body)",
                fontWeight: 600,
              }}
            />
            <Button
              minimal
              text={t("common.delete")}
              onClick={() => void (deleteTarget && removePlot(deleteTarget))}
              style={{
                borderRadius: 10,
                background: "var(--danger)",
                color: "var(--text-inverse)",
                fontWeight: 600,
              }}
            />
          </div>
        </div>
      </Dialog>

      <PlotSummaryDialog
        plot={summaryPlot}
        indicators={indicators}
        onClose={() => setSummaryPlot(null)}
      />

      <AnalysePlotsDialog
        isOpen={isAnalyseOpen}
        plots={selectedPlots}
        activeProjectId={activeProjectId}
        onClose={() => setIsAnalyseOpen(false)}
        onFinished={(successfulPlots) => void refreshAfterAnalysis(successfulPlots)}
      />
    </div>
  );
}
