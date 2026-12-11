import { useEffect, useMemo, useState } from "react";

import { commandErrorMessage, type Session } from "../../module-01/sessionCommands";
import {
  compareProjectTimeline,
  compareSessions,
  detectChangeAreas,
  exportComparisonJson,
  getChangeSummary,
} from "../services/temporalApi";
import type {
  ComparisonRecord,
  SessionComparisonReport,
  SpatialChangeReport,
  TimelineStepSummary,
} from "../types/temporal";
import { translate } from "../../../lib/i18n";

type ComparisonBundle = {
  pairKey: string;
  report: SessionComparisonReport | null;
  error: string | null;
};

type TimelineBundle = {
  key: string;
  steps: TimelineStepSummary[];
};

export function useTemporalComparison(projectId: string, sessions: Session[]) {
  const [beforeOverride, setBeforeOverride] = useState<string | null>(null);
  const [afterOverride, setAfterOverride] = useState<string | null>(null);
  const [threshold, setThreshold] = useState<number>(15);
  const [minAreaM2, setMinAreaM2] = useState<number>(10);
  const [runNonce, setRunNonce] = useState(0);

  const [bundle, setBundle] = useState<ComparisonBundle>({
    pairKey: "",
    report: null,
    error: null,
  });
  const [timelineBundle, setTimelineBundle] = useState<TimelineBundle>({
    key: "",
    steps: [],
  });
  const [history, setHistory] = useState<ComparisonRecord[]>([]);
  const [spatialState, setSpatialState] = useState<{
    pairKey: string;
    report: SpatialChangeReport | null;
    error: string | null;
  }>({ pairKey: "", report: null, error: null });
  const [isDetecting, setIsDetecting] = useState(false);
  const [isExporting, setIsExporting] = useState(false);
  const [exportNotice, setExportNotice] = useState<string | null>(null);

  const orderedSessions = useMemo(
    () =>
      [...sessions]
        .filter((s) => s.status === "active")
        .sort((a, b) => {
          if (Boolean(a.dateStart) !== Boolean(b.dateStart)) return a.dateStart ? -1 : 1;
          return (
            (a.dateStart ?? "").localeCompare(b.dateStart ?? "") ||
            a.createdAt.localeCompare(b.createdAt)
          );
        }),
    [sessions],
  );

  const selectableSessions = orderedSessions.length > 0 ? orderedSessions : sessions;
  const datedSessions = selectableSessions.filter((s) => Boolean(s.dateStart));
  const defaultPool = datedSessions.length >= 2 ? datedSessions : selectableSessions;

  const beforeId =
    beforeOverride && selectableSessions.some((s) => s.id === beforeOverride)
      ? beforeOverride
      : (defaultPool[0]?.id ?? "");

  const afterId =
    afterOverride && selectableSessions.some((s) => s.id === afterOverride)
      ? afterOverride
      : (defaultPool[defaultPool.length - 1]?.id ?? "");

  const hasDistinctPair = beforeId !== "" && afterId !== "" && beforeId !== afterId;
  const currentPairKey = hasDistinctPair
    ? `${projectId}:${beforeId}:${afterId}:${threshold}:${runNonce}`
    : "";

  const isRunning = hasDistinctPair && bundle.pairKey !== currentPairKey;
  const report = bundle.pairKey === currentPairKey ? bundle.report : null;
  const compareError = bundle.pairKey === currentPairKey ? bundle.error : null;

  const spatialPairKey = `${beforeId}:${afterId}:${minAreaM2}`;
  const spatial = spatialState.pairKey === spatialPairKey ? spatialState.report : null;
  const spatialError = spatialState.pairKey === spatialPairKey ? spatialState.error : null;

  useEffect(() => {
    if (!hasDistinctPair || !currentPairKey) return;
    let cancelled = false;

    compareSessions(beforeId, afterId, threshold)
      .then(async (result) => {
        if (cancelled) return;
        setBundle({ pairKey: currentPairKey, report: result, error: null });
        try {
          const rows = await getChangeSummary(projectId);
          if (!cancelled) setHistory(rows);
        } catch {
          // History refresh is non-blocking.
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setBundle({
            pairKey: currentPairKey,
            report: null,
            error: commandErrorMessage(err),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [hasDistinctPair, currentPairKey, beforeId, afterId, threshold, projectId]);

  useEffect(() => {
    if (!projectId) return;
    let cancelled = false;

    getChangeSummary(projectId)
      .then((rows) => {
        if (!cancelled) setHistory(rows);
      })
      .catch(() => {
        if (!cancelled) setHistory([]);
      });

    return () => {
      cancelled = true;
    };
  }, [projectId]);

  const timelineKey = `${projectId}:${orderedSessions.length}:${threshold}:${runNonce}`;
  useEffect(() => {
    if (!projectId || orderedSessions.length < 2) return;
    let cancelled = false;

    compareProjectTimeline(projectId, threshold)
      .then((steps) => {
        if (!cancelled) setTimelineBundle({ key: timelineKey, steps });
      })
      .catch(() => {
        if (!cancelled) setTimelineBundle({ key: timelineKey, steps: [] });
      });

    return () => {
      cancelled = true;
    };
  }, [projectId, orderedSessions.length, threshold, timelineKey]);

  const timelineSteps = timelineBundle.key === timelineKey ? timelineBundle.steps : [];

  const handleDetectSpatial = async () => {
    if (!hasDistinctPair) return;
    setIsDetecting(true);
    try {
      const detected = await detectChangeAreas(beforeId, afterId, minAreaM2);
      setSpatialState({ pairKey: spatialPairKey, report: detected, error: null });
    } catch (err: unknown) {
      setSpatialState({
        pairKey: spatialPairKey,
        report: null,
        error: commandErrorMessage(err),
      });
    } finally {
      setIsDetecting(false);
    }
  };

  const handleExportComparison = async (comparisonId: string) => {
    setIsExporting(true);
    setExportNotice(null);
    try {
      const savedPath = await exportComparisonJson(comparisonId);
      setExportNotice(translate("m10.hist.exported", { path: savedPath }));
    } catch (err: unknown) {
      setExportNotice(translate("m10.hist.exportFailed", { error: commandErrorMessage(err) }));
    } finally {
      setIsExporting(false);
    }
  };

  return {
    selectableSessions,
    beforeId,
    afterId,
    setBeforeOverride,
    setAfterOverride,
    threshold,
    setThreshold,
    minAreaM2,
    setMinAreaM2,
    triggerAnalyze: () => setRunNonce((n) => n + 1),
    hasDistinctPair,
    isRunning,
    report,
    compareError,
    history,
    timelineSteps,
    spatial,
    spatialError,
    isDetecting,
    handleDetectSpatial,
    isExporting,
    exportNotice,
    clearExportNotice: () => setExportNotice(null),
    handleExportComparison,
  };
}
