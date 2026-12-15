import { invoke } from "@tauri-apps/api/core";

/** Aggregate of one indicator across a project's plots. */
interface IndicatorAggregate {
  indicator: string;
  unit: string | null;
  plots: number;
  mean: number;
  min: number;
  max: number;
}

interface PluginUsage {
  pluginId: string;
  /** Images with a stored full-image result from this plugin. */
  images: number;
  /** Plots with stored indicators from this plugin. */
  plots: number;
  lastRunAt: string | null;
}

interface ComparisonRecord {
  id: string;
  beforeDate: string;
  afterDate: string;
  intervalDays: number;
  metric: string;
  beforeValue: number;
  afterValue: number;
  delta: number;
  magnitude: number;
  magnitudeLevel: "rendah" | "sedang" | "tinggi";
  createdAt: string;
}

interface SessionStat {
  sessionId: string;
  sessionName: string;
  images: number;
  geotaggedImages: number;
  dateStart: string | null;
}

export interface PlotIndicatorRow {
  plot: string;
  plugin: string;
  executionId: string | null;
  indicator: string;
  unit: string | null;
  value: number | null;
  textValue: string | null;
  createdAt: string;
}

export interface ProjectDashboard {
  projectId: string;
  sessions: number;
  images: number;
  geotaggedImages: number;
  plots: number;
  plotAreaHa: number;
  /** All stored plugin outputs: `imagePluginResults + plotPluginRuns`. */
  pluginResults: number;
  imagePluginResults: number;
  plotPluginRuns: number;
  indicatorAggregates: IndicatorAggregate[];
  plugins: PluginUsage[];
  latestComparison: ComparisonRecord | null;
  sessionStats: SessionStat[];
  plotIndicators: PlotIndicatorRow[];
  comparisons: ComparisonRecord[];
}

export interface PluginResultRow {
  imageId: string;
  filePath: string;
  pluginId: string;
  metric: string;
  unit: string | null;
  value: number | null;
  textValue: string | null;
  createdAt: string;
}

export function getProjectDashboard(projectId: string): Promise<ProjectDashboard> {
  return invoke<ProjectDashboard>("get_project_dashboard", { projectId });
}

export function listDashboardPluginResults(
  projectId: string,
  limit = 200,
): Promise<PluginResultRow[]> {
  return invoke<PluginResultRow[]>("list_dashboard_plugin_results", { projectId, limit });
}

export interface PluginExportFilter {
  plugin?: string;
  source?: string;
  query?: string;
  sinceIso?: string;
}

export interface ExportOptions {
  outputPath?: string | null;
  previewOnly?: boolean;
  /** UI language for generated text (only the HTML report has any). */
  lang?: "en" | "id";
  /** Optional subset of CSV column keys to include. */
  columns?: string[];
  /** Optional active explorer filter for plugin-results CSV export. */
  filter?: PluginExportFilter;
}

export function exportDashboardCsv(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("export_dashboard_plot_csv", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
    columns: options.columns ?? null,
    filter: options.filter ?? null,
  });
}

export function exportDashboardImagesCsv(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("export_dashboard_images_csv", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
    columns: options.columns ?? null,
  });
}

export function exportDashboardGeojson(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("export_dashboard_plots_geojson", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
  });
}

export function exportDashboardJson(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("export_dashboard_json", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
  });
}

/** Human-readable metric value. */
export function formatMetric(row: PluginResultRow): string {
  if (row.value !== null) {
    const digits = Math.abs(row.value) >= 100 ? 0 : 2;
    return `${row.value.toFixed(digits)}${row.unit ? ` ${row.unit}` : ""}`;
  }
  return row.textValue ?? "";
}

export function generateDashboardReport(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("generate_dashboard_report", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
    lang: options.lang ?? null,
  });
}
