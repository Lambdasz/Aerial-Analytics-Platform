import { invoke } from "@tauri-apps/api/core";
import type { TaskSnapshot } from "../lib/backgroundTasks";
import { localizeError } from "../lib/i18n/errors";
import type {
  BatchPreflightReport,
  HealthStatusDto,
  JobHandleDto,
  JobRetentionPolicy,
  JobStatusDto,
  PluginDetailsDto,
  PluginSummary,
  RetentionSettingsDto,
  RunCleanupPreviewDto,
  RunCleanupReportDto,
  StandardJobResult,
  StartJobRequestDto,
  StartPluginBatchRequest,
  TargetDescriptorDto,
} from "../types/plugin";

export function formatErrorMessage(error: unknown): string {
  return localizeError(error);
}

// ---------------------------------------------------------------------------
// 1. Discovery & Registry Commands
// ---------------------------------------------------------------------------

export function getInstalledPlugins(): Promise<PluginSummary[]> {
  return invoke<PluginSummary[]>("get_installed_plugins");
}

export function reloadPlugins(): Promise<PluginSummary[]> {
  return invoke<PluginSummary[]>("reload_plugins");
}

export function getPluginDetails(pluginId: string): Promise<PluginDetailsDto> {
  return invoke<PluginDetailsDto>("get_plugin_details", { pluginId });
}

export function queryCompatiblePlugins(target: TargetDescriptorDto): Promise<PluginSummary[]> {
  return invoke<PluginSummary[]>("query_compatible_plugins", { target });
}

export function checkPluginHealth(pluginId: string): Promise<HealthStatusDto> {
  return invoke<HealthStatusDto>("check_plugin_health", { pluginId });
}

// ---------------------------------------------------------------------------
// 2. Lifecycle & State Commands
// ---------------------------------------------------------------------------

export function installPlugin(archivePath: string): Promise<PluginSummary> {
  return invoke<PluginSummary>("install_plugin", { archivePath });
}

export function removePlugin(pluginId: string): Promise<void> {
  return invoke<void>("remove_plugin", { pluginId });
}

export function setPluginStatus(pluginId: string, enabled: boolean): Promise<void> {
  return invoke<void>("set_plugin_status", { pluginId, enabled });
}

export function setPluginsStatus(pluginIds: string[], enabled: boolean): Promise<PluginSummary[]> {
  return invoke<PluginSummary[]>("set_plugins_status", { pluginIds, enabled });
}

/**
 * Updates plugin configuration overrides on the backend.
 *
 * @note Backend handler `plugin_manager::lifecycle::update_plugin_config` is registered in `lib.rs`.
 */
export function updatePluginConfig(
  pluginId: string,
  customParams: Record<string, unknown>,
): Promise<void> {
  return invoke<void>("update_plugin_config", { pluginId, customParams });
}

// ---------------------------------------------------------------------------
// 3. Execution & Supervisor Commands
// ---------------------------------------------------------------------------

export function startPluginJob(request: StartJobRequestDto): Promise<JobHandleDto> {
  return invoke<JobHandleDto>("start_plugin_job", { request });
}

export function abortPluginJob(jobId: string): Promise<void> {
  return invoke<void>("abort_plugin_job", { jobId });
}

export function getJobStatus(jobId: string): Promise<JobStatusDto> {
  return invoke<JobStatusDto>("get_job_status", { jobId });
}

export function getJobResult(jobId: string): Promise<StandardJobResult> {
  return invoke<StandardJobResult>("get_job_result", { jobId });
}

export function inspectPluginBatch(
  request: StartPluginBatchRequest,
): Promise<BatchPreflightReport> {
  return invoke<BatchPreflightReport>("inspect_plugin_batch", { request });
}

export function startPluginBatch(request: StartPluginBatchRequest): Promise<TaskSnapshot> {
  return invoke<TaskSnapshot>("start_plugin_batch", { request });
}

// ---------------------------------------------------------------------------
// Downloadable assets (model weights)
// ---------------------------------------------------------------------------

/** One downloadable file of a plugin (Rust `AssetStatusDto`). */
export interface PluginAssetStatus {
  path: string;
  url: string;
  /** Host of `url`, shown before the download. */
  host: string;
  sizeBytes: number;
  description: string | null;
  /** Already downloaded with the declared size. */
  present: boolean;
}

export function getPluginAssets(pluginId: string): Promise<PluginAssetStatus[]> {
  return invoke<PluginAssetStatus[]>("get_plugin_assets", { pluginId });
}

/** Starts downloading every missing asset; progress arrives as background task events. */
export function downloadPluginAssets(pluginId: string): Promise<TaskSnapshot> {
  return invoke<TaskSnapshot>("download_plugin_assets", { pluginId });
}

// ---------------------------------------------------------------------------
// 4. Run-Folder Retention & Manual Cleanup Commands
// ---------------------------------------------------------------------------

export function getJobRetentionPolicy(): Promise<RetentionSettingsDto> {
  return invoke<RetentionSettingsDto>("get_job_retention_policy");
}

export function setJobRetentionPolicy(policy: JobRetentionPolicy): Promise<RetentionSettingsDto> {
  return invoke<RetentionSettingsDto>("set_job_retention_policy", { policy });
}

export function previewUnreferencedPluginRuns(): Promise<RunCleanupPreviewDto> {
  return invoke<RunCleanupPreviewDto>("preview_unreferenced_plugin_runs");
}

export function cleanupUnreferencedPluginRuns(): Promise<RunCleanupReportDto> {
  return invoke<RunCleanupReportDto>("cleanup_unreferenced_plugin_runs");
}
