import { invoke } from "@tauri-apps/api/core";

/** Aggregate of one indicator across a project's plots. */
export interface IndicatorAggregate {
  indicator: string;
  unit: string | null;
  plots: number;
  mean: number;
  min: number;
  max: number;
}

export interface PluginUsage {
  pluginId: string;
  images: number;
  lastRunAt: string | null;
}

export interface ComparisonRecord {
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

export interface SessionStat {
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
  pluginResults: number;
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
  overlayPath?: string | null;
  outputJsonPath?: string | null;
}

export interface PluginOutputStatistics {
  total_trees?: number;
  avg_confidence?: number;
  counted_at?: string;
  density_value?: number;
  density_unit?: string;
  area_m2?: number;
  removed_low_confidence?: number;
  threshold_used?: number;
  plot_id?: string | null;
  trees_outside_area?: number;
  [key: string]: unknown;
}

export interface PluginOutputMetadata {
  plugin_version?: string;
  model_name?: string;
  model_version?: string | null;
  executed_at?: string;
  device?: string;
  image_id?: string;
  project_id?: string;
  processing_time_s?: number;
  warnings?: string[];
  [key: string]: unknown;
}

export interface PluginOutputDocument {
  status?: string;
  detections?: Record<string, unknown>[];
  statistics?: PluginOutputStatistics;
  metadata?: PluginOutputMetadata;
  [key: string]: unknown;
}

const PROJECT_KEY = "m1_last_project_id";

/** Project currently selected in Module 1. */
export function currentProjectId(): string | null {
  try {
    const raw = window.localStorage.getItem(PROJECT_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as unknown;
    if (typeof parsed === "string" && parsed) return parsed;
    if (parsed && typeof parsed === "object" && "id" in parsed) {
      const id = (parsed as { id?: unknown }).id;
      if (typeof id === "string" && id) return id;
    }
    return null;
  } catch {
    return null;
  }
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

export function getDashboardPluginOutput(
  projectId: string,
  imageId: string,
  pluginId: string,
): Promise<PluginOutputDocument | null> {
  return invoke<PluginOutputDocument | null>("get_dashboard_plugin_output", {
    projectId,
    imageId,
    pluginId,
  });
}

export interface ExportOptions {
  outputPath?: string | null;
  previewOnly?: boolean;
}

export function exportDashboardCsv(
  projectId: string,
  options: ExportOptions = {},
): Promise<string> {
  return invoke<string>("export_dashboard_plot_csv", {
    projectId,
    outputPath: options.outputPath ?? null,
    previewOnly: options.previewOnly ?? false,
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
    const digits = Number.isInteger(row.value) || Math.abs(row.value) >= 100 ? 0 : 2;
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
  });
}
