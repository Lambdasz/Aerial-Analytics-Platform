import { invoke } from "@tauri-apps/api/core";

import type {
  ChangeMagnitudeEntry,
  ComparisonRecord,
  LandCoverChange,
  MultiPeriodReport,
  SessionComparisonReport,
  SessionObservationPeriods,
  SignificantChangeArea,
  SpatialChangeReport,
  TemporalPluginStatusReport,
  TimelineStepSummary,
  TreeCountChange,
  VegetationChangeReport,
} from "../types/temporal";

export function getTemporalPluginStatus(
  beforeSessionId?: string,
  afterSessionId?: string,
): Promise<TemporalPluginStatusReport> {
  return invoke<TemporalPluginStatusReport>("get_temporal_plugin_status", {
    beforeSessionId: beforeSessionId || null,
    afterSessionId: afterSessionId || null,
  });
}

export function getObservationPeriods(sessionId: string) {
  return invoke<SessionObservationPeriods>("get_observation_periods", { sessionId });
}

export function getVegetationChange(sessionId: string) {
  return invoke<VegetationChangeReport>("get_vegetation_change", { sessionId });
}

export function getLandCoverChanges(
  beforeClasses: Record<string, string>,
  afterClasses: Record<string, string>,
) {
  return invoke<LandCoverChange[]>("get_land_cover_changes", { beforeClasses, afterClasses });
}

export function getTreeCountChanges(
  beforeCounts: Record<string, number>,
  afterCounts: Record<string, number>,
) {
  return invoke<TreeCountChange[]>("get_tree_count_changes", { beforeCounts, afterCounts });
}

export function getChangeMagnitudes(
  beforeValues: Record<string, number>,
  afterValues: Record<string, number>,
) {
  return invoke<ChangeMagnitudeEntry[]>("get_change_magnitudes", { beforeValues, afterValues });
}

export function getSignificantChangeAreas(
  beforeValues: Record<string, number>,
  afterValues: Record<string, number>,
  threshold?: number,
) {
  return invoke<SignificantChangeArea[]>("get_significant_change_areas", {
    beforeValues,
    afterValues,
    threshold,
  });
}

export function compareSessions(
  beforeSessionId: string,
  afterSessionId: string,
  threshold?: number,
): Promise<SessionComparisonReport> {
  return invoke<SessionComparisonReport>("compare_sessions", {
    beforeSessionId,
    afterSessionId,
    threshold,
  });
}

export function compareProjectTimeline(
  projectId: string,
  threshold?: number,
): Promise<TimelineStepSummary[]> {
  return invoke<TimelineStepSummary[]>("compare_project_timeline", {
    projectId,
    threshold,
  });
}

export function compareSelectedPeriods(
  projectId: string,
  sessionIds: string[],
  threshold?: number,
): Promise<MultiPeriodReport> {
  return invoke<MultiPeriodReport>("compare_selected_periods", {
    projectId,
    sessionIds,
    threshold,
  });
}

export function getChangeSummary(projectId: string): Promise<ComparisonRecord[]> {
  return invoke<ComparisonRecord[]>("get_change_summary", { projectId });
}

export function exportComparisonJson(comparisonId: string): Promise<string> {
  return invoke<string>("export_comparison_json", { comparisonId });
}

export function exportComparisonReportHtml(comparisonId: string): Promise<string> {
  return invoke<string>("export_comparison_report_html", { comparisonId });
}

export function exportComparisonCsv(comparisonId: string): Promise<string> {
  return invoke<string>("export_comparison_csv", { comparisonId });
}

export function detectChangeAreas(
  beforeSessionId: string,
  afterSessionId: string,
  minAreaM2 = 10,
): Promise<SpatialChangeReport> {
  return invoke<SpatialChangeReport>("detect_change_areas", {
    beforeSessionId,
    afterSessionId,
    minAreaM2,
  });
}
