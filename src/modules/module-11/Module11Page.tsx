import { memo, useCallback, useEffect, useMemo, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { Button, Callout, Dialog, HTMLTable, Icon, Intent, Spinner, Tag } from "@blueprintjs/core";

import { Bar } from "../../components/charts/bar";
import { Donut } from "../../components/charts/donut";
import { Line } from "../../components/charts/line";
import { StackedBar } from "../../components/charts/stacked-bar";
import { Stick } from "../../components/charts/stick";
import { useCurrentProject } from "../../shell/currentProject";
import { commandErrorMessage } from "../module-01/sessionCommands";
import { loadImageThumbnail } from "../../lib/imagePreview";
import { M11Select } from "./M11Select";
import { PlotComparisonCard } from "./PlotComparisonCard";
import {
  type ExportOptions,
  type PluginResultRow,
  type ProjectDashboard,
  exportDashboardCsv,
  exportDashboardGeojson,
  exportDashboardJson,
  formatMetric,
  generateDashboardReport,
  getProjectDashboard,
  listDashboardPluginResults,
} from "./module11Commands";

import "./Module11Page.css";
import { getLocale, useI18n, type MessageKey } from "../../lib/i18n";

type ExportKind = "csv" | "geojson" | "json" | "report";

interface ExportConfig {
  kind: ExportKind;
  title: MessageKey;
  defaultStem: string;
  extension: string;
  filterName: MessageKey;
  action: (projectId: string, options?: ExportOptions) => Promise<string>;
}

const EXPORT_CONFIGS: Record<ExportKind, ExportConfig> = {
  csv: {
    kind: "csv",
    title: "m11.export.csvTitle",
    defaultStem: "plugin_results",
    extension: "csv",
    filterName: "m11.export.csvFilter",
    action: exportDashboardCsv,
  },
  geojson: {
    kind: "geojson",
    title: "m11.export.geojsonTitle",
    defaultStem: "plots",
    extension: "geojson",
    filterName: "m11.export.geojsonFilter",
    action: exportDashboardGeojson,
  },
  json: {
    kind: "json",
    title: "m11.export.jsonTitle",
    defaultStem: "dashboard",
    extension: "json",
    filterName: "m11.export.jsonFilter",
    action: exportDashboardJson,
  },
  report: {
    kind: "report",
    title: "m11.export.reportTitle",
    defaultStem: "dashboard_report",
    extension: "html",
    filterName: "m11.export.reportFilter",
    action: generateDashboardReport,
  },
};

/** Magnitude levels arrive as stored Indonesian ids (`rendah`/`sedang`/`tinggi`). */
const LEVEL_KEYS: Readonly<Record<string, MessageKey>> = {
  rendah: "m10.level.low",
  sedang: "m10.level.medium",
  tinggi: "m10.level.high",
};

function parseCsvLine(line: string): string[] {
  const cells: string[] = [];
  let current = "";
  let inQuotes = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (inQuotes) {
      if (ch === '"' && line[i + 1] === '"') {
        current += '"';
        i += 1;
      } else if (ch === '"') {
        inQuotes = false;
      } else {
        current += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === ",") {
      cells.push(current);
      current = "";
    } else {
      current += ch;
    }
  }
  cells.push(current);
  return cells;
}

function defaultExportFileName(config: ExportConfig): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  return `${config.defaultStem}_${stamp}.${config.extension}`;
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function StatCard({
  label,
  value,
  hint,
}: {
  label: string;
  value: string | number;
  hint?: string;
}) {
  return (
    <div className="m11-stat">
      <div className="m11-stat__label">{label}</div>
      <div className="m11-stat__value">{value}</div>
      {hint && <div className="m11-stat__hint">{hint}</div>}
    </div>
  );
}

/** Memoized compact 3 + 2 charts grid so explorer typing/modal actions never re-render SVGs. */
const AnalyticsChartsGrid = memo(function AnalyticsChartsGrid({
  dashboard,
}: {
  dashboard: ProjectDashboard;
}) {
  const { t } = useI18n();
  const sessionStacked = useMemo(() => {
    const stats = dashboard.sessionStats ?? [];
    if (stats.length === 0) return null;
    return {
      labels: stats.map((session) => session.sessionName),
      series: [
        {
          name: t("m11.chart.withGps"),
          values: stats.map((session) => session.geotaggedImages),
          color: "var(--chart-1)",
        },
        {
          name: t("m11.chart.withoutGps"),
          values: stats.map((session) => Math.max(0, session.images - session.geotaggedImages)),
          color: "var(--chart-4)",
        },
      ],
    };
  }, [dashboard.sessionStats, t]);

  const gpsSlices = useMemo(() => {
    if (dashboard.images === 0) return [];
    const withGps = dashboard.geotaggedImages;
    const withoutGps = Math.max(0, dashboard.images - withGps);
    const slices = [];
    if (withGps > 0) {
      slices.push({ label: t("m11.chart.withGps"), value: withGps, color: "var(--chart-1)" });
    }
    if (withoutGps > 0) {
      slices.push({ label: t("m11.chart.withoutGps"), value: withoutGps, color: "var(--chart-4)" });
    }
    return slices;
  }, [dashboard.images, dashboard.geotaggedImages, t]);

  const pluginStickData = useMemo(
    () =>
      dashboard.plugins.map((plugin) => ({
        label: plugin.pluginId,
        value: plugin.images + plugin.plots,
      })),
    [dashboard.plugins],
  );

  // Show top 8 percentage/compact indicators in bar chart so labels remain readable;
  // full list is always visible in the table right beneath it.
  const indicatorChartData = useMemo(
    () =>
      dashboard.indicatorAggregates.slice(0, 8).map((aggregate) => ({
        label: aggregate.indicator.replace(/_/g, " "),
        value: Number(aggregate.mean.toFixed(2)),
      })),
    [dashboard.indicatorAggregates],
  );

  const temporalChart = useMemo(() => {
    const list = (dashboard.comparisons ?? []).slice().reverse();
    if (list.length < 2) return null;
    return {
      labels: list.map((item) => item.afterDate),
      series: [
        {
          name: t("m10.vis.before"),
          values: list.map((item) => Number(item.beforeValue.toFixed(2))),
          color: "var(--chart-4)",
        },
        {
          name: t("m10.vis.after"),
          values: list.map((item) => Number(item.afterValue.toFixed(2))),
          color: "var(--chart-1)",
        },
      ],
    };
  }, [dashboard.comparisons, t]);

  const comparisons = dashboard.comparisons ?? [];

  return (
    <>
      <div className="m11-grid-3">
        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">{t("m11.chart.imagesPerSession")}</span>
            <span className="m11-pill">
              {t("m11.pill.sessions", { count: (dashboard.sessionStats ?? []).length })}
            </span>
          </div>
          <div className="m11-chart-box">
            {sessionStacked ? (
              <StackedBar labels={sessionStacked.labels} series={sessionStacked.series} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">{t("m01.stats.noSessions")}</div>
                <div className="m11-empty__sub">{t("m11.chart.importHint")}</div>
              </div>
            )}
          </div>
        </section>

        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">{t("m11.chart.gpsComposition")}</span>
            <span className="m11-pill">{t("m11.pill.images", { count: dashboard.images })}</span>
          </div>
          <div className="m11-chart-box">
            {gpsSlices.length > 0 ? (
              <Donut slices={gpsSlices} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">{t("m01.stats.noImages")}</div>
                <div className="m11-empty__sub">{t("m11.chart.gpsHint")}</div>
              </div>
            )}
          </div>
        </section>

        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">{t("m11.chart.runsPerPlugin")}</span>
            <span className="m11-pill">
              {t("m11.pill.plugins", { count: dashboard.plugins.length })}
            </span>
          </div>
          <div className="m11-chart-box">
            {pluginStickData.length > 0 ? (
              <Stick data={pluginStickData} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">{t("m11.chart.noRuns")}</div>
                <div className="m11-empty__sub">{t("m11.chart.runsHint")}</div>
              </div>
            )}
          </div>
        </section>
      </div>

      <div className="m11-grid-2">
        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">{t("m11.chart.indicatorMeans")}</span>
            <span className="m11-pill">
              {t("m11.pill.metrics", { count: dashboard.indicatorAggregates.length })}
            </span>
          </div>
          {dashboard.indicatorAggregates.length === 0 ? (
            <div className="m11-empty">
              <div className="m11-empty__title">{t("m11.chart.noIndicators")}</div>
              <div className="m11-empty__sub">{t("m11.chart.indicatorsHint")}</div>
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="m11-chart-box--sm">
                <Bar data={indicatorChartData} />
              </div>
              <div className="m11-table-scroll">
                <table className="m11-table">
                  <thead>
                    <tr>
                      <th>{t("m11.pc.indicator")}</th>
                      <th>{t("m09.rank.min")}</th>
                      <th>{t("m09.rank.mean")}</th>
                      <th>{t("m09.rank.max")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {dashboard.indicatorAggregates.map((agg) => (
                      <tr key={`${agg.indicator}-${agg.unit ?? ""}`}>
                        <td style={{ color: "var(--m11-ink)", fontWeight: 500 }}>
                          {agg.indicator.replace(/_/g, " ")}
                        </td>
                        <td>{agg.min.toFixed(2)}</td>
                        <td>
                          {agg.mean.toFixed(2)}
                          {agg.unit ? ` ${agg.unit}` : ""}
                        </td>
                        <td>{agg.max.toFixed(2)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </section>

        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">{t("m11.chart.temporal")}</span>
            <span className="m11-pill">
              {t("m11.pill.comparisons", { count: comparisons.length })}
            </span>
          </div>
          {comparisons.length === 0 ? (
            <div className="m11-empty" style={{ minHeight: 240 }}>
              <div className="m11-empty__title">{t("m11.chart.noTemporal")}</div>
              <div className="m11-empty__sub">{t("m11.chart.temporalHint")}</div>
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              {temporalChart && (
                <div className="m11-chart-box--sm">
                  <Line labels={temporalChart.labels} series={temporalChart.series} />
                </div>
              )}
              <div className="m11-table-scroll">
                <table className="m11-table">
                  <thead>
                    <tr>
                      <th>{t("m11.col.period")}</th>
                      <th>{t("m11.col.interval")}</th>
                      <th>{t("m11.col.delta")}</th>
                      <th>{t("m10.zone.col.severity")}</th>
                      <th>{t("m11.col.metric")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {comparisons.map((comp) => (
                      <tr key={comp.id}>
                        <td>
                          {comp.beforeDate} → {comp.afterDate}
                        </td>
                        <td>{t("m10.hist.days", { count: comp.intervalDays })}</td>
                        <td
                          style={{
                            fontWeight: 600,
                            color: comp.delta >= 0 ? "var(--m11-success)" : "var(--m11-danger)",
                          }}
                        >
                          {comp.delta >= 0 ? "+" : ""}
                          {comp.delta.toFixed(2)} pp
                        </td>
                        <td>
                          <span className="m11-pill">
                            {LEVEL_KEYS[comp.magnitudeLevel]
                              ? t(LEVEL_KEYS[comp.magnitudeLevel])
                              : comp.magnitudeLevel}
                          </span>
                        </td>
                        <td>{comp.metric.replace(/_/g, " ")}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </section>
      </div>
    </>
  );
});

/** Memoized Plugin Result Explorer so typing/filtering never re-renders the charts above. */
const PluginResultExplorer = memo(function PluginResultExplorer({
  results,
  onSelectRow,
  onOpenExport,
}: {
  results: PluginResultRow[];
  onSelectRow: (row: PluginResultRow) => void;
  onOpenExport: () => void;
}) {
  const { t, formatDateTime } = useI18n();
  const [query, setQuery] = useState("");
  const [pluginFilter, setPluginFilter] = useState("all");
  const [targetFilter, setTargetFilter] = useState("all");
  const [dateFilter, setDateFilter] = useState("all");
  const [filterNow, setFilterNow] = useState(() => Date.now());
  const [sortBy, setSortBy] = useState("newest");

  const handleDateFilterChange = (next: string) => {
    setFilterNow(Date.now());
    setDateFilter(next);
  };

  const plugins = useMemo(
    () => Array.from(new Set(results.map((row) => row.pluginId))).sort(),
    [results],
  );

  const hasActiveFilters =
    query.trim() !== "" ||
    pluginFilter !== "all" ||
    targetFilter !== "all" ||
    dateFilter !== "all" ||
    sortBy !== "newest";

  const resetFilters = () => {
    setQuery("");
    setPluginFilter("all");
    setTargetFilter("all");
    setDateFilter("all");
    setSortBy("newest");
  };

  const filtered = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    const startOfToday = new Date(filterNow);
    startOfToday.setHours(0, 0, 0, 0);
    const todayMs = startOfToday.getTime();

    const matched = results.filter((row) => {
      if (pluginFilter !== "all" && row.pluginId !== pluginFilter) return false;
      const isPlot = row.imageId.startsWith("plot:");
      if (targetFilter === "plot" && !isPlot) return false;
      if (targetFilter === "image" && isPlot) return false;

      if (dateFilter !== "all") {
        const ts = Date.parse(row.createdAt);
        if (Number.isNaN(ts)) return false;
        if (dateFilter === "today" && ts < todayMs) return false;
        if (dateFilter === "7d" && filterNow - ts > 7 * 86_400_000) return false;
        if (dateFilter === "30d" && filterNow - ts > 30 * 86_400_000) return false;
      }

      if (!trimmed) return true;
      return (
        fileName(row.filePath).toLowerCase().includes(trimmed) ||
        row.pluginId.toLowerCase().includes(trimmed) ||
        row.metric.toLowerCase().includes(trimmed)
      );
    });

    if (sortBy === "newest") return matched;
    const copy = matched.slice();
    if (sortBy === "oldest") {
      copy.sort((a, b) => a.createdAt.localeCompare(b.createdAt));
    } else if (sortBy === "value_desc") {
      copy.sort(
        (a, b) => (b.value ?? Number.NEGATIVE_INFINITY) - (a.value ?? Number.NEGATIVE_INFINITY),
      );
    } else if (sortBy === "value_asc") {
      copy.sort(
        (a, b) => (a.value ?? Number.POSITIVE_INFINITY) - (b.value ?? Number.POSITIVE_INFINITY),
      );
    }
    return copy;
  }, [results, pluginFilter, targetFilter, dateFilter, filterNow, sortBy, query]);

  return (
    <section className="m11-card m11-card--popover">
      <div className="m11-card__head">
        <div className="m11-card__title-group">
          <span className="m11-card__title">{t("m11.explorer.title")}</span>
          <span className="m11-pill">
            {t("m11.explorer.rows", { shown: filtered.length, count: results.length })}
          </span>
        </div>
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          {results.length > 0 && (
            <>
              <input
                type="search"
                className="m11-input"
                placeholder={t("m11.explorer.search")}
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
              <M11Select
                ariaLabel={t("m11.explorer.filterPlugin")}
                icon="cube"
                value={pluginFilter}
                onChange={setPluginFilter}
                options={[
                  { value: "all", label: t("m11.explorer.allPlugins") },
                  ...plugins.map((pluginId) => ({ value: pluginId, label: pluginId })),
                ]}
              />
              <M11Select
                ariaLabel={t("m11.explorer.filterSource")}
                icon="layers"
                value={targetFilter}
                onChange={setTargetFilter}
                options={[
                  { value: "all", label: t("m11.explorer.allTargets") },
                  { value: "plot", label: t("m11.explorer.plotsOnly") },
                  { value: "image", label: t("m11.explorer.imagesOnly") },
                ]}
              />
              <M11Select
                ariaLabel={t("m11.explorer.filterDate")}
                icon="calendar"
                value={dateFilter}
                onChange={handleDateFilterChange}
                options={[
                  { value: "all", label: t("m11.explorer.allDates") },
                  { value: "today", label: t("m01.stats.today") },
                  { value: "7d", label: t("m11.explorer.last7") },
                  { value: "30d", label: t("m11.explorer.last30") },
                ]}
              />
              <M11Select
                ariaLabel={t("m11.explorer.sort")}
                icon="sort"
                value={sortBy}
                onChange={setSortBy}
                options={[
                  { value: "newest", label: t("shell.picker.recentHeading") },
                  { value: "oldest", label: t("m11.explorer.oldest") },
                  { value: "value_desc", label: t("m11.explorer.highest") },
                  { value: "value_asc", label: t("m11.explorer.lowest") },
                ]}
              />
              {hasActiveFilters && (
                <button type="button" className="m11-btn m11-btn--ghost" onClick={resetFilters}>
                  {t("m11.explorer.reset")}
                </button>
              )}
            </>
          )}
          <button type="button" className="m11-btn m11-btn--primary" onClick={onOpenExport}>
            <Icon icon="export" size={14} />
            <span>{t("m10.hist.col.export")}</span>
          </button>
        </div>
      </div>

      {filtered.length === 0 ? (
        <div className="m11-empty" style={{ minHeight: 165 }}>
          <div className="m11-empty__title">
            {results.length === 0 ? t("m11.explorer.noData") : t("m11.explorer.noMatch")}
          </div>
          <div className="m11-empty__sub">
            {results.length === 0 ? t("m11.explorer.noDataHint") : t("m11.explorer.noMatchHint")}
          </div>
        </div>
      ) : (
        <div className="m11-table-scroll m11-table-scroll--tall">
          <table className="m11-table m11-table--interactive">
            <thead>
              <tr>
                <th>{t("m11.col.target")}</th>
                <th>{t("m11.col.plugin")}</th>
                <th>{t("m11.col.metric")}</th>
                <th>{t("m11.col.value")}</th>
                <th>{t("m11.col.recorded")}</th>
              </tr>
            </thead>
            <tbody>
              {filtered.slice(0, 200).map((row, index) => (
                <tr
                  key={`${row.imageId}-${row.pluginId}-${row.metric}-${index}`}
                  onClick={() => onSelectRow(row)}
                >
                  <td style={{ color: "var(--m11-ink)", fontWeight: 500 }}>
                    {fileName(row.filePath)}
                  </td>
                  <td>{row.pluginId}</td>
                  <td>{row.metric.replace(/_/g, " ")}</td>
                  <td style={{ fontWeight: 500 }}>{formatMetric(row)}</td>
                  <td style={{ fontSize: 11, color: "var(--m11-muted)" }}>
                    {formatDateTime(row.createdAt)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
});

/** Image preview + details for one explorer row. */
function ResultRowDialog({ row, onClose }: { row: PluginResultRow | null; onClose: () => void }) {
  const { t, formatDateTime } = useI18n();
  const [preview, setPreview] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const isPlotRow = row?.imageId.startsWith("plot:") ?? false;

  useEffect(() => {
    if (!row || row.imageId.startsWith("plot:")) return;
    let cancelled = false;
    loadImageThumbnail(row.filePath)
      .then((url) => {
        if (!cancelled) setPreview(url);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [row]);

  const openInGallery = () => {
    window.dispatchEvent(new CustomEvent("open-module", { detail: { moduleId: "module-03" } }));
    window.dispatchEvent(new CustomEvent("open-gallery-tab"));
    onClose();
  };

  return (
    <Dialog
      isOpen={row !== null}
      onClose={onClose}
      title={t("m11.detail.title")}
      style={{ width: 520 }}
    >
      <div className="bp6-dialog-body">
        {row && (
          <>
            {!isPlotRow && (
              <div
                style={{
                  height: 200,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  background: "var(--color-studio-mist, #f5f5f7)",
                  borderRadius: 12,
                  overflow: "hidden",
                  marginBottom: 12,
                }}
              >
                {preview ? (
                  <img
                    src={preview}
                    alt={fileName(row.filePath)}
                    style={{ maxWidth: "100%", maxHeight: "100%", objectFit: "contain" }}
                  />
                ) : failed ? (
                  <span style={{ fontSize: 11, color: "var(--color-slate)" }}>
                    {t("m11.detail.noPreview")}
                  </span>
                ) : (
                  <Spinner size={22} />
                )}
              </div>
            )}
            <HTMLTable compact striped style={{ width: "100%" }}>
              <tbody>
                <tr>
                  <td>{isPlotRow ? t("m11.detail.plot") : t("m11.detail.image")}</td>
                  <td style={{ textAlign: "right" }}>
                    {isPlotRow ? row.filePath.replace(/^Plot:\s*/, "") : fileName(row.filePath)}
                  </td>
                </tr>
                <tr>
                  <td>{t("m11.col.plugin")}</td>
                  <td style={{ textAlign: "right" }}>{row.pluginId}</td>
                </tr>
                <tr>
                  <td>{t("m11.col.metric")}</td>
                  <td style={{ textAlign: "right" }}>
                    {row.metric.replace(/_/g, " ")} = {formatMetric(row)}
                  </td>
                </tr>
                <tr>
                  <td>{t("m11.col.recorded")}</td>
                  <td style={{ textAlign: "right" }}>{formatDateTime(row.createdAt)}</td>
                </tr>
              </tbody>
            </HTMLTable>
          </>
        )}
      </div>
      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          <Button text={t("common.close")} onClick={onClose} />
          <Button
            intent={Intent.PRIMARY}
            icon="map"
            text={t("m11.detail.openGallery")}
            onClick={openInGallery}
          />
        </div>
      </div>
    </Dialog>
  );
}

/**
 * Module 11: analytics dashboard and reporting.
 */
export function Module11Page() {
  const { t, locale } = useI18n();
  const { currentProjectId } = useCurrentProject();
  const projectId = currentProjectId ?? "";

  const [isLoading, setIsLoading] = useState(Boolean(projectId));
  const [error, setError] = useState<string | null>(null);
  const [dashboard, setDashboard] = useState<ProjectDashboard | null>(null);
  const [results, setResults] = useState<PluginResultRow[]>([]);
  const [selectedResult, setSelectedResult] = useState<PluginResultRow | null>(null);
  const [isExportOpen, setIsExportOpen] = useState(false);
  const [exportKind, setExportKind] = useState<ExportKind>("csv");
  const [previewContent, setPreviewContent] = useState<string | null>(null);
  const [isLoadingPreview, setIsLoadingPreview] = useState(false);
  const [csvRawMode, setCsvRawMode] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);

  const [prevProjectId, setPrevProjectId] = useState(projectId);
  if (prevProjectId !== projectId) {
    setPrevProjectId(projectId);
    setIsLoading(Boolean(projectId));
    setError(null);
    setSelectedResult(null);
    setIsExportOpen(false);
    setPreviewContent(null);
    if (!projectId) {
      setDashboard(null);
      setResults([]);
    }
  }

  useEffect(() => {
    if (!projectId) return;
    let cancelled = false;
    Promise.all([getProjectDashboard(projectId), listDashboardPluginResults(projectId, 200)])
      .then(([summary, rows]) => {
        if (cancelled) return;
        setDashboard(summary);
        setResults(rows);
        setIsLoading(false);
        setError(null);
      })
      .catch((err) => {
        if (!cancelled) {
          setError(commandErrorMessage(err));
          setIsLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, reloadToken]);

  const load = () => {
    setError(null);
    setIsLoading(true);
    setReloadToken((token) => token + 1);
  };

  const activeExportConfig = EXPORT_CONFIGS[exportKind];

  const loadExportPreview = useCallback(
    async (kind: ExportKind) => {
      if (!projectId) return;
      const config = EXPORT_CONFIGS[kind];
      setExportKind(kind);
      setIsLoadingPreview(true);
      setPreviewContent(null);
      setCsvRawMode(false);
      setError(null);
      try {
        const content = await config.action(projectId, { previewOnly: true, lang: getLocale() });
        setPreviewContent(content);
      } catch (err) {
        setError(commandErrorMessage(err));
      } finally {
        setIsLoadingPreview(false);
      }
    },
    [projectId],
  );

  const openExportModal = useCallback(() => {
    setIsExportOpen(true);
    void loadExportPreview(exportKind);
  }, [exportKind, loadExportPreview]);

  const handleSelectRow = useCallback((row: PluginResultRow) => {
    setSelectedResult(row);
  }, []);

  const saveExportAs = async () => {
    if (!projectId) return;
    const config = EXPORT_CONFIGS[exportKind];
    setIsSaving(true);
    setError(null);
    try {
      const chosenPath = await save({
        title: t("m11.export.saveTitle", { title: t(config.title) }),
        defaultPath: defaultExportFileName(config),
        filters: [{ name: t(config.filterName), extensions: [config.extension] }],
      });
      if (!chosenPath) return;
      await config.action(projectId, { outputPath: chosenPath, lang: locale });
      setIsExportOpen(false);
    } catch (err) {
      setError(commandErrorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  const quickDownloadExport = async () => {
    if (!projectId) return;
    const config = EXPORT_CONFIGS[exportKind];
    setIsSaving(true);
    setError(null);
    try {
      await config.action(projectId, { lang: locale });
      setIsExportOpen(false);
    } catch (err) {
      setError(commandErrorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  const previewCsvRows = useMemo(() => {
    if (exportKind !== "csv" || !previewContent) return null;
    const lines = previewContent.split(/\r?\n/).filter((line) => line.length > 0);
    if (lines.length === 0) return { headers: [] as string[], rows: [] as string[][] };
    return {
      headers: parseCsvLine(lines[0]),
      rows: lines.slice(1).map(parseCsvLine),
    };
  }, [exportKind, previewContent]);

  return (
    <div className="m11-page">
      <header className="m11-header">
        <div>
          <span className="m11-header__badge">{t("m11.page.badge")}</span>
          <h1 className="m11-header__title">{t("m11.page.title")}</h1>
          <div className="m11-header__sub">{t("m11.page.subtitle")}</div>
        </div>
        <button type="button" className="m11-btn" onClick={load} disabled={!projectId || isLoading}>
          <Icon icon="refresh" size={14} />
          <span>{isLoading ? t("common.loading") : t("common.refresh")}</span>
        </button>
      </header>

      {error && (
        <Callout intent={Intent.DANGER} title={t("m11.page.error")}>
          {error}
        </Callout>
      )}

      {isLoading ? (
        <div style={{ padding: 48, textAlign: "center" }}>
          <Spinner size={32} />
        </div>
      ) : !dashboard ? (
        <section className="m11-card">
          <div className="m11-empty" style={{ minHeight: 220 }}>
            <div className="m11-empty__title">{t("m11.page.emptyTitle")}</div>
            <div className="m11-empty__sub">{t("m11.page.emptyBody")}</div>
          </div>
        </section>
      ) : (
        <>
          <div className="m11-stats">
            <StatCard label={t("m11.stat.sessions")} value={dashboard.sessions} />
            <StatCard
              label={t("m11.stat.images")}
              value={dashboard.images}
              hint={t("m11.stat.geotagged", { count: dashboard.geotaggedImages })}
            />
            <StatCard
              label={t("m11.stat.plots")}
              value={dashboard.plots}
              hint={t("m11.stat.totalArea", { ha: dashboard.plotAreaHa.toFixed(2) })}
            />
            <StatCard
              label={t("m11.stat.pluginResults")}
              value={dashboard.pluginResults}
              hint={t("m11.stat.resultsSplit", {
                images: dashboard.imagePluginResults,
                plots: dashboard.plotPluginRuns,
              })}
            />
            <StatCard
              label={t("m11.stat.latestComparison")}
              value={
                dashboard.latestComparison
                  ? `${dashboard.latestComparison.delta > 0 ? "+" : ""}${dashboard.latestComparison.delta.toFixed(2)} pp`
                  : "-"
              }
              hint={
                dashboard.latestComparison
                  ? `${dashboard.latestComparison.beforeDate} → ${dashboard.latestComparison.afterDate}`
                  : t("m11.stat.needTwoDates")
              }
            />
          </div>

          <PlotComparisonCard
            key={dashboard.projectId}
            plotIndicators={dashboard.plotIndicators ?? []}
          />

          <AnalyticsChartsGrid dashboard={dashboard} />

          <PluginResultExplorer
            key={`explorer-${dashboard.projectId}`}
            results={results}
            onSelectRow={handleSelectRow}
            onOpenExport={openExportModal}
          />
        </>
      )}

      <Dialog
        isOpen={isExportOpen}
        onClose={() => !isSaving && setIsExportOpen(false)}
        title={t("m11.export.previewTitle")}
        style={{ width: 880, maxWidth: "92vw" }}
      >
        <div
          className="bp6-dialog-body"
          style={{ display: "flex", flexDirection: "column", gap: 12 }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 12,
              flexWrap: "wrap",
            }}
          >
            <div style={{ fontSize: 12, color: "var(--color-slate)" }}>
              <strong>{t(activeExportConfig.title)}</strong>
              {exportKind === "csv" && previewCsvRows
                ? ` (${t("m11.export.csvRows", { count: previewCsvRows.rows.length })})`
                : ""}
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              {exportKind === "csv" && previewCsvRows && (
                <button
                  type="button"
                  className="m11-btn m11-btn--ghost"
                  onClick={() => setCsvRawMode((prev) => !prev)}
                >
                  {csvRawMode ? t("m11.export.tableView") : t("m11.export.rawCsv")}
                </button>
              )}
              <M11Select
                ariaLabel={t("m11.export.format")}
                icon="document"
                value={exportKind}
                disabled={isSaving}
                onChange={(next) => void loadExportPreview(next as ExportKind)}
                options={[
                  { value: "csv", label: t("m11.export.optCsv") },
                  { value: "geojson", label: t("m11.export.optGeojson") },
                  { value: "json", label: t("m11.export.optJson") },
                  { value: "report", label: t("m11.export.optReport") },
                ]}
              />
            </div>
          </div>

          <div style={{ maxHeight: "60vh", overflow: "auto" }}>
            {isLoadingPreview ? (
              <div style={{ padding: 48, textAlign: "center" }}>
                <Spinner size={28} />
              </div>
            ) : exportKind === "report" && previewContent !== null ? (
              <iframe
                title={t("m11.export.reportPreview")}
                srcDoc={previewContent}
                sandbox=""
                style={{
                  width: "100%",
                  height: "58vh",
                  border: "1px solid #d6d6d6",
                  borderRadius: 8,
                  background: "#ffffff",
                }}
              />
            ) : exportKind === "csv" && previewCsvRows && previewContent !== null ? (
              csvRawMode ? (
                <pre
                  style={{
                    margin: 0,
                    padding: 12,
                    borderRadius: 8,
                    background: "#f8fafc",
                    border: "1px solid #e2e8f0",
                    fontSize: 12,
                    overflowX: "auto",
                  }}
                >
                  {previewContent}
                </pre>
              ) : (
                <HTMLTable compact bordered style={{ width: "100%", fontSize: 12 }}>
                  <thead>
                    <tr>
                      {previewCsvRows.headers.map((header) => (
                        <th key={header}>{header}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {previewCsvRows.rows.slice(0, 200).map((cells, rowIdx) => {
                      const execNum = Number(cells[0]) || 0;
                      const tinted = execNum % 2 === 0;
                      return (
                        <tr key={rowIdx} style={{ background: tinted ? "#f1f5f9" : "#ffffff" }}>
                          {cells.map((cell, cellIdx) => (
                            <td key={cellIdx}>
                              {cellIdx === 0 ? (
                                <Tag minimal intent={Intent.PRIMARY}>
                                  #{cell}
                                </Tag>
                              ) : (
                                cell
                              )}
                            </td>
                          ))}
                        </tr>
                      );
                    })}
                  </tbody>
                </HTMLTable>
              )
            ) : previewContent !== null ? (
              <pre
                style={{
                  margin: 0,
                  padding: 12,
                  borderRadius: 8,
                  background: "#f8fafc",
                  border: "1px solid #e2e8f0",
                  fontSize: 12,
                  overflowX: "auto",
                }}
              >
                {previewContent}
              </pre>
            ) : null}
          </div>
        </div>
        <div className="bp6-dialog-footer">
          <div className="bp6-dialog-footer-actions">
            <button
              type="button"
              className="m11-btn"
              onClick={() => setIsExportOpen(false)}
              disabled={isSaving}
            >
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="m11-btn"
              disabled={isLoadingPreview || isSaving}
              onClick={() => void saveExportAs()}
            >
              <Icon icon="folder-open" size={14} />
              <span>{t("m11.export.saveAs")}</span>
            </button>
            <button
              type="button"
              className="m11-btn m11-btn--primary"
              disabled={isLoadingPreview || isSaving}
              onClick={() => void quickDownloadExport()}
            >
              <Icon icon="download" size={14} />
              <span>{isSaving ? t("m03.common.saving") : t("m11.export.download")}</span>
            </button>
          </div>
        </div>
      </Dialog>

      <ResultRowDialog
        key={selectedResult ? `${selectedResult.imageId}-${selectedResult.metric}` : "empty"}
        row={selectedResult}
        onClose={() => setSelectedResult(null)}
      />
    </div>
  );
}
