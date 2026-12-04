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
  type PluginOutputDocument,
  type PluginResultRow,
  type ProjectDashboard,
  exportDashboardCsv,
  exportDashboardGeojson,
  exportDashboardJson,
  formatMetric,
  generateDashboardReport,
  getDashboardPluginOutput,
  getProjectDashboard,
  listDashboardPluginResults,
} from "./module11Commands";

import "./Module11Page.css";

type ExportKind = "csv" | "geojson" | "json" | "report";

interface ExportConfig {
  kind: ExportKind;
  title: string;
  defaultStem: string;
  extension: string;
  filterName: string;
  action: (projectId: string, options?: ExportOptions) => Promise<string>;
}

const EXPORT_CONFIGS: Record<ExportKind, ExportConfig> = {
  csv: {
    kind: "csv",
    title: "Semua hasil plugin (CSV)",
    defaultStem: "plugin_results",
    extension: "csv",
    filterName: "Spreadsheet CSV",
    action: exportDashboardCsv,
  },
  geojson: {
    kind: "geojson",
    title: "Plot (GeoJSON)",
    defaultStem: "plots",
    extension: "geojson",
    filterName: "GeoJSON",
    action: exportDashboardGeojson,
  },
  json: {
    kind: "json",
    title: "Ringkasan dasbor (JSON)",
    defaultStem: "dashboard",
    extension: "json",
    filterName: "JSON",
    action: exportDashboardJson,
  },
  report: {
    kind: "report",
    title: "Laporan siap cetak (HTML)",
    defaultStem: "dashboard_report",
    extension: "html",
    filterName: "Laporan HTML",
    action: generateDashboardReport,
  },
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

function formatCompactNumber(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(2);
}

function sanitizePluginOutputForPreview(doc: PluginOutputDocument): Record<string, unknown> {
  const { geojson: _omittedGeojson, ...rest } = doc;
  void _omittedGeojson;
  return rest;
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
  const sessionStacked = useMemo(() => {
    const stats = dashboard.sessionStats ?? [];
    if (stats.length === 0) return null;
    return {
      labels: stats.map((session) => session.sessionName),
      series: [
        {
          name: "Dengan GPS",
          values: stats.map((session) => session.geotaggedImages),
          color: "var(--chart-1)",
        },
        {
          name: "Tanpa GPS",
          values: stats.map((session) => Math.max(0, session.images - session.geotaggedImages)),
          color: "var(--chart-4)",
        },
      ],
    };
  }, [dashboard.sessionStats]);

  const gpsSlices = useMemo(() => {
    if (dashboard.images === 0) return [];
    const withGps = dashboard.geotaggedImages;
    const withoutGps = Math.max(0, dashboard.images - withGps);
    const slices = [];
    if (withGps > 0) {
      slices.push({ label: "Dengan GPS", value: withGps, color: "var(--chart-1)" });
    }
    if (withoutGps > 0) {
      slices.push({ label: "Tanpa GPS", value: withoutGps, color: "var(--chart-4)" });
    }
    return slices;
  }, [dashboard.images, dashboard.geotaggedImages]);

  const pluginStickData = useMemo(
    () =>
      dashboard.plugins.map((plugin) => ({
        label: plugin.pluginId,
        value: plugin.images,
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
          name: "Sebelum",
          values: list.map((item) => Number(item.beforeValue.toFixed(2))),
          color: "var(--chart-4)",
        },
        {
          name: "Sesudah",
          values: list.map((item) => Number(item.afterValue.toFixed(2))),
          color: "var(--chart-1)",
        },
      ],
    };
  }, [dashboard.comparisons]);

  const comparisons = dashboard.comparisons ?? [];

  return (
    <>
      <div className="m11-grid-3">
        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">Citra per sesi</span>
            <span className="m11-pill">{(dashboard.sessionStats ?? []).length} sesi</span>
          </div>
          <div className="m11-chart-box">
            {sessionStacked ? (
              <StackedBar labels={sessionStacked.labels} series={sessionStacked.series} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">Belum ada sesi</div>
                <div className="m11-empty__sub">Impor citra dari Modul 01.</div>
              </div>
            )}
          </div>
        </section>

        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">Komposisi koordinat GPS</span>
            <span className="m11-pill">{dashboard.images} citra</span>
          </div>
          <div className="m11-chart-box">
            {gpsSlices.length > 0 ? (
              <Donut slices={gpsSlices} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">Belum ada citra</div>
                <div className="m11-empty__sub">Proporsi GPS muncul setelah impor.</div>
              </div>
            )}
          </div>
        </section>

        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">Eksekusi per plugin</span>
            <span className="m11-pill">{dashboard.plugins.length} plugin</span>
          </div>
          <div className="m11-chart-box">
            {pluginStickData.length > 0 ? (
              <Stick data={pluginStickData} />
            ) : (
              <div className="m11-empty">
                <div className="m11-empty__title">Belum ada eksekusi</div>
                <div className="m11-empty__sub">Jalankan plugin dari Modul 02 atau tab Plot.</div>
              </div>
            )}
          </div>
        </section>
      </div>

      <div className="m11-grid-2">
        <section className="m11-card">
          <div className="m11-card__head">
            <span className="m11-card__title">Rata-rata indikator</span>
            <span className="m11-pill">{dashboard.indicatorAggregates.length} metrik</span>
          </div>
          {dashboard.indicatorAggregates.length === 0 ? (
            <div className="m11-empty">
              <div className="m11-empty__title">Belum ada indikator</div>
              <div className="m11-empty__sub">Jalankan plugin pada citra atau tab Plot.</div>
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
                      <th>Indikator</th>
                      <th>Min</th>
                      <th>Rata-rata</th>
                      <th>Maks</th>
                    </tr>
                  </thead>
                  <tbody>
                    {dashboard.indicatorAggregates.map((agg) => (
                      <tr key={`${agg.indicator}-${agg.unit ?? ""}`}>
                        <td style={{ color: "var(--m11-ink)", fontWeight: 500 }}>
                          {agg.indicator.replace(/_/g, " ")}
                        </td>
                        <td>{formatCompactNumber(agg.min)}</td>
                        <td>
                          {formatCompactNumber(agg.mean)}
                          {agg.unit ? ` ${agg.unit}` : ""}
                        </td>
                        <td>{formatCompactNumber(agg.max)}</td>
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
            <span className="m11-card__title">Ringkasan temporal</span>
            <span className="m11-pill">{comparisons.length} perbandingan</span>
          </div>
          {comparisons.length === 0 ? (
            <div className="m11-empty" style={{ minHeight: 240 }}>
              <div className="m11-empty__title">Belum ada perbandingan temporal</div>
              <div className="m11-empty__sub">
                Jalankan perbandingan antar-tanggal di Modul 10 untuk melihat tren perubahan.
              </div>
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
                      <th>Periode</th>
                      <th>Interval</th>
                      <th>Delta</th>
                      <th>Tingkat</th>
                      <th>Metrik</th>
                    </tr>
                  </thead>
                  <tbody>
                    {comparisons.map((comp) => (
                      <tr key={comp.id}>
                        <td>
                          {comp.beforeDate} → {comp.afterDate}
                        </td>
                        <td>{comp.intervalDays} hari</td>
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
                          <span className="m11-pill">{comp.magnitudeLevel}</span>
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
          <span className="m11-card__title">Penjelajah hasil plugin</span>
          <span className="m11-pill">
            {filtered.length} / {results.length} baris
          </span>
        </div>
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          {results.length > 0 && (
            <>
              <input
                type="search"
                className="m11-input"
                placeholder="Cari target atau metrik..."
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
              <M11Select
                ariaLabel="Filter plugin"
                icon="cube"
                value={pluginFilter}
                onChange={setPluginFilter}
                options={[
                  { value: "all", label: "Semua plugin" },
                  ...plugins.map((pluginId) => ({ value: pluginId, label: pluginId })),
                ]}
              />
              <M11Select
                ariaLabel="Filter sumber target"
                icon="layers"
                value={targetFilter}
                onChange={setTargetFilter}
                options={[
                  { value: "all", label: "Semua target" },
                  { value: "plot", label: "Plot saja" },
                  { value: "image", label: "Citra saja" },
                ]}
              />
              <M11Select
                ariaLabel="Filter rentang tanggal"
                icon="calendar"
                value={dateFilter}
                onChange={handleDateFilterChange}
                options={[
                  { value: "all", label: "Semua tanggal" },
                  { value: "today", label: "Hari ini" },
                  { value: "7d", label: "7 hari terakhir" },
                  { value: "30d", label: "30 hari terakhir" },
                ]}
              />
              <M11Select
                ariaLabel="Urutkan hasil"
                icon="sort"
                value={sortBy}
                onChange={setSortBy}
                options={[
                  { value: "newest", label: "Terbaru" },
                  { value: "oldest", label: "Terlama" },
                  { value: "value_desc", label: "Nilai tertinggi" },
                  { value: "value_asc", label: "Nilai terendah" },
                ]}
              />
              {hasActiveFilters && (
                <button type="button" className="m11-btn m11-btn--ghost" onClick={resetFilters}>
                  Reset
                </button>
              )}
            </>
          )}
          <button type="button" className="m11-btn m11-btn--primary" onClick={onOpenExport}>
            <Icon icon="export" size={14} />
            <span>Ekspor</span>
          </button>
        </div>
      </div>

      {filtered.length === 0 ? (
        <div className="m11-empty" style={{ minHeight: 165 }}>
          <div className="m11-empty__title">
            {results.length === 0 ? "Belum ada data tersimpan" : "Tidak ada hasil yang cocok"}
          </div>
          <div className="m11-empty__sub">
            {results.length === 0
              ? "Jalankan plugin pada citra atau plot agar metriknya muncul di sini."
              : "Coba ubah kata kunci pencarian atau pilih plugin lain."}
          </div>
        </div>
      ) : (
        <div className="m11-table-scroll m11-table-scroll--tall">
          <table className="m11-table m11-table--interactive">
            <thead>
              <tr>
                <th>Target</th>
                <th>Plugin</th>
                <th>Metrik</th>
                <th>Nilai</th>
                <th>Tercatat</th>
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
                    {new Date(row.createdAt).toLocaleString()}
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

/** Image/overlay preview + run metrics + plugin_output.json details for one explorer row. */
function ResultRowDialog({
  projectId,
  row,
  allResults,
  onClose,
}: {
  projectId: string;
  row: PluginResultRow | null;
  allResults: PluginResultRow[];
  onClose: () => void;
}) {
  const [originalPreview, setOriginalPreview] = useState<string | null>(null);
  const [overlayPreview, setOverlayPreview] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [showOverlay, setShowOverlay] = useState(() => Boolean(row?.overlayPath));
  const [pluginOutput, setPluginOutput] = useState<PluginOutputDocument | null>(null);
  const [showRawJson, setShowRawJson] = useState(false);

  const isPlotRow = row?.imageId.startsWith("plot:") ?? false;
  const overlayPath = !isPlotRow ? (row?.overlayPath ?? null) : null;
  const outputJsonPath = !isPlotRow ? (row?.outputJsonPath ?? null) : null;

  const siblingRows = useMemo(() => {
    if (!row) return [];
    return allResults
      .filter((item) => item.imageId === row.imageId && item.pluginId === row.pluginId)
      .slice()
      .sort((left, right) => left.metric.localeCompare(right.metric));
  }, [allResults, row]);

  useEffect(() => {
    if (!row || row.imageId.startsWith("plot:")) return;
    let cancelled = false;
    loadImageThumbnail(row.filePath)
      .then((url) => {
        if (!cancelled) setOriginalPreview(url);
      })
      .catch(() => {
        if (!cancelled && !overlayPath) setFailed(true);
      });
    if (overlayPath) {
      loadImageThumbnail(overlayPath)
        .then((url) => {
          if (!cancelled) setOverlayPreview(url);
        })
        .catch(() => {
          if (!cancelled) setShowOverlay(false);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [row, overlayPath]);

  useEffect(() => {
    if (!row || row.imageId.startsWith("plot:") || !outputJsonPath || !projectId) return;
    let cancelled = false;
    getDashboardPluginOutput(projectId, row.imageId, row.pluginId)
      .then((doc) => {
        if (!cancelled) setPluginOutput(doc);
      })
      .catch(() => {
        if (!cancelled) setPluginOutput(null);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, row, outputJsonPath]);

  const activePreview =
    showOverlay && overlayPreview ? overlayPreview : (originalPreview ?? overlayPreview);

  const openInGallery = () => {
    window.dispatchEvent(new CustomEvent("open-module", { detail: { moduleId: "module-03" } }));
    window.dispatchEvent(new CustomEvent("open-gallery-tab"));
    onClose();
  };

  return (
    <Dialog isOpen={row !== null} onClose={onClose} title="Detail hasil" style={{ width: 600 }}>
      <div className="bp6-dialog-body" style={{ maxHeight: "75vh", overflowY: "auto" }}>
        {row && (
          <>
            {!isPlotRow && (
              <>
                {overlayPath && (
                  <div style={{ display: "flex", gap: 6, marginBottom: 8 }}>
                    <button
                      type="button"
                      className={`m11-btn m11-btn--ghost${showOverlay ? " m11-btn--primary" : ""}`}
                      style={{ height: 28, fontSize: 12 }}
                      onClick={() => setShowOverlay(true)}
                      disabled={!overlayPreview}
                    >
                      Overlay hasil
                    </button>
                    <button
                      type="button"
                      className={`m11-btn m11-btn--ghost${!showOverlay ? " m11-btn--primary" : ""}`}
                      style={{ height: 28, fontSize: 12 }}
                      onClick={() => setShowOverlay(false)}
                    >
                      Citra asli
                    </button>
                  </div>
                )}
                <div
                  style={{
                    height: 210,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    background: "var(--color-studio-mist, #f5f5f7)",
                    borderRadius: 12,
                    overflow: "hidden",
                    marginBottom: 12,
                  }}
                >
                  {activePreview ? (
                    <img
                      src={activePreview}
                      alt={fileName(row.filePath)}
                      style={{ maxWidth: "100%", maxHeight: "100%", objectFit: "contain" }}
                    />
                  ) : failed ? (
                    <span style={{ fontSize: 11, color: "var(--color-slate)" }}>
                      pratinjau tidak tersedia
                    </span>
                  ) : (
                    <Spinner size={22} />
                  )}
                </div>
              </>
            )}
            <HTMLTable compact striped style={{ width: "100%" }}>
              <tbody>
                <tr>
                  <td>{isPlotRow ? "Plot" : "Citra"}</td>
                  <td style={{ textAlign: "right" }}>
                    {isPlotRow ? row.filePath.replace(/^Plot:\s*/, "") : fileName(row.filePath)}
                  </td>
                </tr>
                <tr>
                  <td>Plugin</td>
                  <td style={{ textAlign: "right" }}>{row.pluginId}</td>
                </tr>
                <tr>
                  <td>Metrik</td>
                  <td style={{ textAlign: "right" }}>
                    {row.metric.replace(/_/g, " ")} = {formatMetric(row)}
                  </td>
                </tr>
                <tr>
                  <td>Tercatat</td>
                  <td style={{ textAlign: "right" }}>{new Date(row.createdAt).toLocaleString()}</td>
                </tr>
              </tbody>
            </HTMLTable>

            {siblingRows.length > 1 && (
              <div style={{ marginTop: 12 }}>
                <div
                  style={{
                    fontSize: 12,
                    fontWeight: 600,
                    color: "var(--m11-ink)",
                    marginBottom: 6,
                  }}
                >
                  Semua metrik eksekusi ({siblingRows.length})
                </div>
                <HTMLTable compact striped style={{ width: "100%" }}>
                  <tbody>
                    {siblingRows.map((item) => (
                      <tr
                        key={`${item.metric}-${item.createdAt}`}
                        style={
                          item.metric === row.metric
                            ? { background: "var(--m11-accent-tint, #e2edff)" }
                            : undefined
                        }
                      >
                        <td>{item.metric.replace(/_/g, " ")}</td>
                        <td style={{ textAlign: "right", fontWeight: 500 }}>
                          {formatMetric(item)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </HTMLTable>
              </div>
            )}

            {pluginOutput && (
              <div style={{ marginTop: 12 }}>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    marginBottom: 6,
                  }}
                >
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--m11-ink)" }}>
                    Ringkasan plugin_output.json
                  </span>
                  <button
                    type="button"
                    className="m11-btn m11-btn--ghost"
                    style={{ height: 26, fontSize: 11.5 }}
                    onClick={() => setShowRawJson((prev) => !prev)}
                  >
                    {showRawJson ? "Tutup JSON" : "Lihat JSON"}
                  </button>
                </div>
                <HTMLTable compact striped style={{ width: "100%" }}>
                  <tbody>
                    {pluginOutput.status && (
                      <tr>
                        <td>Status</td>
                        <td style={{ textAlign: "right" }}>{pluginOutput.status}</td>
                      </tr>
                    )}
                    {pluginOutput.metadata?.model_name && (
                      <tr>
                        <td>Model</td>
                        <td style={{ textAlign: "right" }}>
                          {pluginOutput.metadata.model_name}
                          {pluginOutput.metadata.device ? ` (${pluginOutput.metadata.device})` : ""}
                        </td>
                      </tr>
                    )}
                    {typeof pluginOutput.metadata?.processing_time_s === "number" && (
                      <tr>
                        <td>Waktu proses</td>
                        <td style={{ textAlign: "right" }}>
                          {pluginOutput.metadata.processing_time_s.toFixed(2)} dtk
                        </td>
                      </tr>
                    )}
                    {typeof pluginOutput.statistics?.threshold_used === "number" && (
                      <tr>
                        <td>Ambang confidence</td>
                        <td style={{ textAlign: "right" }}>
                          {pluginOutput.statistics.threshold_used.toFixed(2)}
                        </td>
                      </tr>
                    )}
                    {Array.isArray(pluginOutput.detections) && (
                      <tr>
                        <td>Deteksi pohon</td>
                        <td style={{ textAlign: "right" }}>
                          {pluginOutput.detections.length} objek
                        </td>
                      </tr>
                    )}
                    {Array.isArray(pluginOutput.metadata?.warnings) &&
                      pluginOutput.metadata.warnings.length > 0 && (
                        <tr>
                          <td>Catatan</td>
                          <td style={{ textAlign: "right" }}>
                            {pluginOutput.metadata.warnings.join("; ")}
                          </td>
                        </tr>
                      )}
                  </tbody>
                </HTMLTable>
                {showRawJson && (
                  <pre
                    style={{
                      marginTop: 8,
                      marginBottom: 0,
                      padding: 10,
                      borderRadius: 8,
                      background: "#f8fafc",
                      border: "1px solid #e2e8f0",
                      fontSize: 11,
                      maxHeight: 180,
                      overflow: "auto",
                    }}
                  >
                    {JSON.stringify(sanitizePluginOutputForPreview(pluginOutput), null, 2)}
                  </pre>
                )}
              </div>
            )}
          </>
        )}
      </div>
      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          <Button text="Tutup" onClick={onClose} />
          <Button
            intent={Intent.PRIMARY}
            icon="map"
            text="Buka di galeri peta"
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
        const content = await config.action(projectId, { previewOnly: true });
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
        title: `Simpan ${config.title}`,
        defaultPath: defaultExportFileName(config),
        filters: [{ name: config.filterName, extensions: [config.extension] }],
      });
      if (!chosenPath) return;
      await config.action(projectId, { outputPath: chosenPath });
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
      await config.action(projectId);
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
          <span className="m11-header__badge">MODUL 11 · DASBOR &amp; PELAPORAN</span>
          <h1 className="m11-header__title">Ringkasan analitik</h1>
          <div className="m11-header__sub">
            Ringkasan sesi penerbangan, plot, hasil plugin, dan perbandingan temporal yang
            tersimpan.
          </div>
        </div>
        <button type="button" className="m11-btn" onClick={load} disabled={!projectId || isLoading}>
          <Icon icon="refresh" size={14} />
          <span>{isLoading ? "Memuat..." : "Muat ulang"}</span>
        </button>
      </header>

      {error && (
        <Callout intent={Intent.DANGER} title="Kesalahan dasbor">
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
            <div className="m11-empty__title">Belum ada data dasbor</div>
            <div className="m11-empty__sub">
              Pilih proyek yang sudah memiliki citra impor untuk melihat analitiknya.
            </div>
          </div>
        </section>
      ) : (
        <>
          <div className="m11-stats">
            <StatCard label="Sesi" value={dashboard.sessions} />
            <StatCard
              label="Citra"
              value={dashboard.images}
              hint={`${dashboard.geotaggedImages} berkoordinat GPS`}
            />
            <StatCard
              label="Plot"
              value={dashboard.plots}
              hint={`total ${dashboard.plotAreaHa.toFixed(2)} ha`}
            />
            <StatCard label="Hasil plugin" value={dashboard.pluginResults} />
            <StatCard
              label="Perbandingan terakhir"
              value={
                dashboard.latestComparison
                  ? `${dashboard.latestComparison.delta > 0 ? "+" : ""}${dashboard.latestComparison.delta.toFixed(2)} pp`
                  : "-"
              }
              hint={
                dashboard.latestComparison
                  ? `${dashboard.latestComparison.beforeDate} → ${dashboard.latestComparison.afterDate}`
                  : "butuh dua tanggal"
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
        title="Pratinjau ekspor"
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
              <strong>{activeExportConfig.title}</strong>
              {exportKind === "csv" && previewCsvRows
                ? ` (${previewCsvRows.rows.length} baris dikelompokkan berdasarkan execution_no)`
                : ""}
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              {exportKind === "csv" && previewCsvRows && (
                <button
                  type="button"
                  className="m11-btn m11-btn--ghost"
                  onClick={() => setCsvRawMode((prev) => !prev)}
                >
                  {csvRawMode ? "Tampilan tabel" : "CSV mentah"}
                </button>
              )}
              <M11Select
                ariaLabel="Format ekspor"
                icon="document"
                value={exportKind}
                disabled={isSaving}
                onChange={(next) => void loadExportPreview(next as ExportKind)}
                options={[
                  { value: "csv", label: "CSV (Semua hasil plugin)" },
                  { value: "geojson", label: "GeoJSON (Plot)" },
                  { value: "json", label: "JSON (Ringkasan dasbor)" },
                  { value: "report", label: "HTML (Laporan siap cetak)" },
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
                title="Pratinjau Laporan HTML"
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
              Batal
            </button>
            <button
              type="button"
              className="m11-btn"
              disabled={isLoadingPreview || isSaving}
              onClick={() => void saveExportAs()}
            >
              <Icon icon="folder-open" size={14} />
              <span>Simpan Sebagai...</span>
            </button>
            <button
              type="button"
              className="m11-btn m11-btn--primary"
              disabled={isLoadingPreview || isSaving}
              onClick={() => void quickDownloadExport()}
            >
              <Icon icon="download" size={14} />
              <span>{isSaving ? "Menyimpan..." : "Unduh"}</span>
            </button>
          </div>
        </div>
      </Dialog>

      <ResultRowDialog
        key={
          selectedResult
            ? `${selectedResult.imageId}-${selectedResult.pluginId}-${selectedResult.metric}`
            : "empty"
        }
        projectId={projectId}
        row={selectedResult}
        allResults={results}
        onClose={() => setSelectedResult(null)}
      />
    </div>
  );
}
