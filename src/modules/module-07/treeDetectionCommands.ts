/**
 * Typed Tauri IPC command wrappers for Module 7 (Tree Detection & Counting).
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  SaveTreeReviewRequest,
  SaveTreeReviewResult,
  TreeDetectionHardwareStatus,
  TreeDetectionRunDetail,
  TreeDetectionRunSummary,
  TreeExportFormat,
  TreeExportResult,
} from "./types";

export async function getTreeDetectionStatus(): Promise<TreeDetectionHardwareStatus> {
  return invoke<TreeDetectionHardwareStatus>("get_tree_detection_status");
}

export async function listTreeDetectionRuns(
  projectId?: string | null,
): Promise<TreeDetectionRunSummary[]> {
  return invoke<TreeDetectionRunSummary[]>("list_tree_detection_runs", {
    projectId: projectId ?? null,
  });
}

export async function loadTreeDetectionRun(params: {
  pluginOutputPath: string;
  overlayPath?: string | null;
  treePointsPath?: string | null;
  bounds?: [number, number, number, number] | null;
  imageId?: string | null;
  sessionId?: string | null;
  executionId?: string | null;
  executionTimeMs?: number | null;
}): Promise<TreeDetectionRunDetail> {
  return invoke<TreeDetectionRunDetail>("load_tree_detection_run", {
    pluginOutputPath: params.pluginOutputPath,
    overlayPath: params.overlayPath ?? null,
    treePointsPath: params.treePointsPath ?? null,
    bounds: params.bounds ?? null,
    imageId: params.imageId ?? null,
    sessionId: params.sessionId ?? null,
    executionId: params.executionId ?? null,
    executionTimeMs: params.executionTimeMs ?? null,
  });
}

export async function saveTreeDetectionReview(
  request: SaveTreeReviewRequest,
): Promise<SaveTreeReviewResult> {
  return invoke<SaveTreeReviewResult>("save_tree_detection_review", { request });
}

export async function exportTreeDetectionResults(params: {
  pluginOutputPath: string;
  format: TreeExportFormat;
  destinationPath?: string | null;
  previewOnly?: boolean;
}): Promise<TreeExportResult> {
  return invoke<TreeExportResult>("export_tree_detection_results", {
    pluginOutputPath: params.pluginOutputPath,
    format: params.format,
    destinationPath: params.destinationPath ?? null,
    previewOnly: params.previewOnly ?? false,
  });
}
