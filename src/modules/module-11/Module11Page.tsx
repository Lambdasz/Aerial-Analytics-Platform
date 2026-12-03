import { useEffect, useMemo, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import {
  Button,
  Callout,
  Card,
  Dialog,
  HTMLSelect,
  HTMLTable,
  Intent,
  NonIdealState,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import { Bar } from "../../components/charts/bar";
import { useCurrentProject } from "../../shell/currentProject";
import { commandErrorMessage } from "../module-01/sessionCommands";
import { loadImageThumbnail } from "../../lib/imagePreview";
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
    <Card
      style={{
        flex: "1 1 160px",
        padding: 16,
        borderRadius: 14,
        background: "var(--color-gallery-white, #fff)",
        border: "1px solid var(--color-hairline-silver, #d6d6d6)",
        boxShadow: "none",
      }}
    >
      <div style={{ fontSize: 11, letterSpacing: "0.06em", color: "var(--color-slate)" }}>
        {label.toUpperCase()}
      </div>
      <div style={{ fontSize: 26, fontWeight: 600, marginTop: 6 }}>{value}</div>
      {hint && <div style={{ fontSize: 11, color: "var(--color-slate)" }}>{hint}</div>}
    </Card>
  );
}

/** Image preview + details for one explorer row. */
function ResultRowDialog({ row, onClose }: { row: PluginResultRow | null; onClose: () => void }) {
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
    <Dialog isOpen={row !== null} onClose={onClose} title="Detail hasil" style={{ width: 520 }}>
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
                    pratinjau tidak tersedia
                  </span>
                ) : (
                  <Spinner size={22} />
                )}
              </div>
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
 *
 * Read-only summary of stored platform results: project totals, indicator
 * aggregates, plugin usage, the latest temporal comparison, an interactive
 * result explorer, and CSV/GeoJSON/JSON exports.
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

  // Sync loading & clear stale data whenever the globally selected project changes.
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

  // Dashboard + explorer rows for the globally selected project.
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

  const indicatorChart = useMemo(
    () =>
      (dashboard?.indicatorAggregates ?? []).map((aggregate) => ({
        label: aggregate.indicator.replace(/_/g, " "),
        value: Number(aggregate.mean.toFixed(2)),
      })),
    [dashboard],
  );

  const pluginChart = useMemo(
    () =>
      (dashboard?.plugins ?? []).map((plugin) => ({
        label: plugin.pluginId,
        value: plugin.images,
      })),
    [dashboard],
  );

  const activeExportConfig = EXPORT_CONFIGS[exportKind];

  const loadExportPreview = async (kind: ExportKind) => {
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
  };

  const openExportModal = () => {
    setIsExportOpen(true);
    void loadExportPreview(exportKind);
  };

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
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        gap: 16,
        height: "100%",
        overflowY: "auto",
        padding: 4,
      }}
    >
      <header style={{ display: "flex", justifyContent: "space-between", gap: 16 }}>
        <div>
          <div style={{ fontSize: 12, color: "var(--color-slate)", letterSpacing: "0.08em" }}>
            MODUL 11 · DASBOR &amp; PELAPORAN
          </div>
          <h1 style={{ margin: "4px 0 2px", fontSize: 26, color: "var(--color-ink)" }}>
            Ringkasan analitik
          </h1>
          <div style={{ fontSize: 12, color: "var(--color-slate)" }}>
            Ringkasan sesi penerbangan, plot, hasil plugin, dan perbandingan temporal yang
            tersimpan.
          </div>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "flex-start", flexWrap: "wrap" }}>
          <Button
            icon="refresh"
            text="Muat ulang"
            onClick={load}
            loading={isLoading}
            disabled={!projectId}
          />
        </div>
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
        <NonIdealState
          icon="dashboard"
          title="Belum ada data dasbor"
          description="Pilih proyek yang sudah memiliki citra impor untuk melihat analitiknya."
        />
      ) : (
        <>
          <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
            <StatCard label="Sesi" value={dashboard.sessions} />
            <StatCard
              label="Citra"
              value={dashboard.images}
              hint={`${dashboard.geotaggedImages} tergeotag`}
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

          <div
            style={{
              display: "grid",
              gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
              gap: 12,
            }}
          >
            <Card style={{ padding: 16, borderRadius: 14 }}>
              <div style={{ fontWeight: 600, marginBottom: 8 }}>Rata-rata indikator</div>
              <div style={{ height: 220 }}>
                {indicatorChart.length > 0 ? (
                  <Bar data={indicatorChart} />
                ) : (
                  <NonIdealState
                    icon="chart"
                    title="Belum ada indikator"
                    description="Jalankan analisis dari tab Plot."
                  />
                )}
              </div>
            </Card>
            <Card style={{ padding: 16, borderRadius: 14 }}>
              <div style={{ fontWeight: 600, marginBottom: 8 }}>Eksekusi per plugin</div>
              <div style={{ height: 220 }}>
                {pluginChart.length > 0 ? (
                  <Bar data={pluginChart} color="#0066cc" />
                ) : (
                  <NonIdealState
                    icon="box"
                    title="Belum ada hasil plugin"
                    description="Jalankan plugin dari Modul 02 atau tab Plot."
                  />
                )}
              </div>
            </Card>
          </div>

          <Card style={{ padding: 20, borderRadius: 14 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 12 }}>
              <div style={{ fontWeight: 600 }}>Penjelajah hasil plugin</div>
              <Tag minimal round>
                {results.length} baris
              </Tag>
              <div style={{ flex: 1 }} />
              <Button
                icon="export"
                intent={Intent.PRIMARY}
                text="Ekspor"
                onClick={openExportModal}
              />
            </div>
            {results.length === 0 ? (
              <div
                style={{
                  minHeight: 190,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  padding: "20px 16px",
                }}
              >
                <NonIdealState
                  icon="search"
                  title="Belum ada data tersimpan"
                  description={
                    <span style={{ maxWidth: 420, display: "inline-block" }}>
                      Jalankan plugin pada citra atau plot agar metriknya muncul di sini.
                    </span>
                  }
                />
              </div>
            ) : (
              <div style={{ maxHeight: 320, overflowY: "auto" }}>
                <HTMLTable striped interactive compact style={{ width: "100%" }}>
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
                    {results.slice(0, 100).map((row, index) => (
                      <tr
                        key={`${row.imageId}-${row.pluginId}-${row.metric}-${index}`}
                        onClick={() => setSelectedResult(row)}
                      >
                        <td>{fileName(row.filePath)}</td>
                        <td style={{ fontSize: 12 }}>{row.pluginId}</td>
                        <td>{row.metric.replace(/_/g, " ")}</td>
                        <td>{formatMetric(row)}</td>
                        <td style={{ fontSize: 11, color: "var(--color-slate)" }}>
                          {new Date(row.createdAt).toLocaleString()}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </HTMLTable>
              </div>
            )}
          </Card>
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
                <Button
                  small
                  minimal
                  text={csvRawMode ? "Tampilan tabel" : "CSV mentah"}
                  onClick={() => setCsvRawMode((prev) => !prev)}
                />
              )}
              <HTMLSelect
                aria-label="Format ekspor"
                value={exportKind}
                disabled={isSaving}
                onChange={(event) => void loadExportPreview(event.target.value as ExportKind)}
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
            <Button text="Batal" onClick={() => setIsExportOpen(false)} disabled={isSaving} />
            <Button
              icon="folder-open"
              text="Simpan Sebagai..."
              disabled={isLoadingPreview || isSaving}
              onClick={() => void saveExportAs()}
            />
            <Button
              intent={Intent.PRIMARY}
              icon="download"
              text="Unduh"
              loading={isSaving}
              disabled={isLoadingPreview}
              onClick={() => void quickDownloadExport()}
            />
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
