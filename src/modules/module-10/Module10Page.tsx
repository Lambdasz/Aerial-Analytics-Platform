import { useEffect, useMemo, useState } from "react";
import {
  Button,
  Callout,
  Card,
  HTMLSelect,
  Intent,
  NonIdealState,
  ProgressBar,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import { useCurrentProject } from "../../shell/currentProject";
import { type Project, listProjects } from "../module-01/projectCommands";
import {
  type Session,
  commandErrorMessage,
  getSessionsByProject,
  isCommandError,
} from "../module-01/sessionCommands";

import {
  type ImageObservation,
  type ObservationSkipReason,
  type SessionObservationPeriods,
  type VegetationChangeReport,
  getObservationPeriods,
  getVegetationChange,
} from "./module10Commands";
import { TemporalComparePanel } from "./TemporalComparePanel";

import "./Module10Page.css";

function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function openPlatformModule(moduleId: string): void {
  window.dispatchEvent(new CustomEvent("open-module", { detail: { moduleId } }));
}

function formatPeriodDate(date: string): string {
  const parsed = new Date(`${date.slice(0, 10)}T00:00:00`);
  if (Number.isNaN(parsed.getTime())) return date;
  return parsed.toLocaleDateString("en-US", {
    weekday: "short",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

function formatTime(capturedAt: string): string {
  return capturedAt.slice(11, 16) || "--:--";
}

function formatPercent(value: number): string {
  return `${value.toFixed(1)}%`;
}

function formatDelta(value: number): string {
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(1)} pp`;
}

function formatGps(observation: ImageObservation): string {
  if (observation.latitude === null || observation.longitude === null) return "No GPS";
  return `${observation.latitude.toFixed(5)}, ${observation.longitude.toFixed(5)}`;
}

function formatAltitude(altitudeM: number | null): string {
  return altitudeM === null ? "—" : `${altitudeM.toFixed(1)} m`;
}

function formatDimensions(observation: ImageObservation): string {
  if (observation.width === null || observation.height === null) return "—";
  return `${observation.width}×${observation.height}`;
}

function skipReasonLabel(reason: ObservationSkipReason): string {
  return reason === "missing_capture_time"
    ? "missing EXIF capture timestamp"
    : "marked not ready for analysis";
}

function directionSummary(change: number): string {
  if (change > 0) return "Canopy coverage expanded between dates";
  if (change < 0) return "Canopy coverage declined between dates";
  return "Canopy coverage remained unchanged";
}

function describeError(err: unknown): string {
  if (isCommandError(err)) {
    return `${err.message} (${err.code})`;
  }
  return commandErrorMessage(err);
}

type AnalysisState = {
  sessionId: string;
  periods: SessionObservationPeriods | null;
  report: VegetationChangeReport | null;
  error: string | null;
};

type SessionsState = {
  projectId: string;
  list: Session[];
};

export function Module10Page() {
  const { currentProjectId, setCurrentProject } = useCurrentProject();

  const [projects, setProjects] = useState<Project[]>([]);
  const [localProjectId, setLocalProjectId] = useState<string>("");
  const [sessionsState, setSessionsState] = useState<SessionsState>({ projectId: "", list: [] });
  const [sessionId, setSessionId] = useState("");
  const [analysis, setAnalysis] = useState<AnalysisState | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [pageError, setPageError] = useState<string | null>(null);
  const [loadingProjects, setLoadingProjects] = useState(true);

  useEffect(() => {
    let alive = true;

    listProjects()
      .then((list) => {
        if (!alive) return;
        setProjects(list);
        const matched =
          (currentProjectId ? list.find((p) => p.id === currentProjectId) : undefined) ?? list[0];
        if (matched) {
          setLocalProjectId(matched.id);
          if (!currentProjectId) {
            setCurrentProject(matched);
          }
        }
      })
      .catch((err: unknown) => {
        if (alive) setPageError(describeError(err));
      })
      .finally(() => {
        if (alive) setLoadingProjects(false);
      });

    return () => {
      alive = false;
    };
  }, [currentProjectId, setCurrentProject, reloadToken]);

  const activeProjectId = useMemo(() => {
    if (currentProjectId && projects.some((p) => p.id === currentProjectId)) {
      return currentProjectId;
    }
    if (localProjectId && projects.some((p) => p.id === localProjectId)) {
      return localProjectId;
    }
    return projects[0]?.id ?? "";
  }, [currentProjectId, localProjectId, projects]);

  useEffect(() => {
    if (!activeProjectId) return;

    let alive = true;

    getSessionsByProject(activeProjectId)
      .then((list) => {
        if (!alive) return;
        setSessionsState({ projectId: activeProjectId, list });
        const first = list.find((session) => session.status === "active") ?? list[0];
        setSessionId((prev) =>
          list.some((session) => session.id === prev) ? prev : (first?.id ?? ""),
        );
      })
      .catch((err: unknown) => {
        if (alive) setPageError(describeError(err));
      });

    return () => {
      alive = false;
    };
  }, [activeProjectId, reloadToken]);

  const sessions = useMemo(
    () => (sessionsState.projectId === activeProjectId ? sessionsState.list : []),
    [sessionsState, activeProjectId],
  );

  const loadingSessions = activeProjectId !== "" && sessionsState.projectId !== activeProjectId;
  const selectedSessionId = sessions.some((session) => session.id === sessionId)
    ? sessionId
    : (sessions[0]?.id ?? "");

  const analysisKey = selectedSessionId ? `${selectedSessionId}:${reloadToken}` : "";
  const loadingAnalysis = analysisKey !== "" && analysis?.sessionId !== analysisKey;
  const periods = analysis?.sessionId === analysisKey ? analysis.periods : null;
  const report = analysis?.sessionId === analysisKey ? analysis.report : null;
  const analysisError = analysis?.sessionId === analysisKey ? analysis.error : null;

  useEffect(() => {
    if (!selectedSessionId || !analysisKey) return;

    let alive = true;

    getObservationPeriods(selectedSessionId)
      .then(async (result) => {
        if (!alive) return;
        if (result.periods.length < 2) {
          setAnalysis({
            sessionId: analysisKey,
            periods: result,
            report: null,
            error: null,
          });
          return;
        }

        const change = await getVegetationChange(selectedSessionId);
        if (!alive) return;
        setAnalysis({
          sessionId: analysisKey,
          periods: result,
          report: change,
          error: null,
        });
      })
      .catch((err: unknown) => {
        if (!alive) return;
        setAnalysis({
          sessionId: analysisKey,
          periods: null,
          report: null,
          error: describeError(err),
        });
      });

    return () => {
      alive = false;
    };
  }, [selectedSessionId, analysisKey]);

  const selectedSession = useMemo(
    () => sessions.find((session) => session.id === selectedSessionId) ?? null,
    [sessions, selectedSessionId],
  );

  const observationCount = useMemo(
    () => periods?.periods.reduce((total, period) => total + period.observations.length, 0) ?? 0,
    [periods],
  );

  const handleProjectChange = (nextProjectId: string) => {
    setLocalProjectId(nextProjectId);
    setPageError(null);
    const chosen = projects.find((project) => project.id === nextProjectId) ?? null;
    setCurrentProject(chosen);
  };

  const hasEnoughPeriods = (periods?.periods.length ?? 0) >= 2;

  return (
    <div className="m10-page">
      <header className="m10-panel m10-header">
        <div className="m10-header__info">
          <div className="m10-header__tag-row">
            <Tag minimal round intent={Intent.PRIMARY}>
              Temporal Analytics
            </Tag>
          </div>
          <h1 className="m10-header__title">Temporal Change Analysis</h1>
          <p className="m10-header__subtitle">
            Track vegetation dynamics, land cover transitions, tree crown counts, and affected
            spatial zones across multi-date aerial surveys.
          </p>
        </div>

        <div className="m10-header__controls">
          <div className="m10-field">
            <span className="m10-field__label">Active Project</span>
            <HTMLSelect
              fill
              aria-label="Active project"
              value={activeProjectId}
              onChange={(event) => handleProjectChange(event.currentTarget.value)}
              disabled={loadingProjects || projects.length === 0}
            >
              {projects.length === 0 && <option value="">No projects available</option>}
              {projects.map((project) => (
                <option key={project.id} value={project.id}>
                  {project.name}
                </option>
              ))}
            </HTMLSelect>
          </div>

          <div className="m10-field">
            <span className="m10-field__label">Session Inspector</span>
            <HTMLSelect
              fill
              aria-label="Flight session inspector"
              value={selectedSessionId}
              onChange={(event) => setSessionId(event.currentTarget.value)}
              disabled={loadingSessions || sessions.length === 0}
            >
              {sessions.length === 0 && <option value="">No flight sessions</option>}
              {sessions.map((session) => (
                <option key={session.id} value={session.id}>
                  {session.name}
                  {session.status === "archived" ? " (archived)" : ""}
                </option>
              ))}
            </HTMLSelect>
          </div>

          <Button
            icon="refresh"
            text="Refresh"
            onClick={() => setReloadToken((token) => token + 1)}
            disabled={loadingProjects}
          />
        </div>
      </header>

      {pageError && (
        <Callout intent={Intent.DANGER} icon="error" title="Unable to load project data">
          {pageError}
        </Callout>
      )}

      {!loadingProjects && projects.length === 0 && (
        <Card className="m10-panel m10-state">
          <NonIdealState
            icon="folder-open"
            title="No aerial projects found"
            description="Create a project and import timestamped aerial survey frames in Image & Project Manager to begin temporal change analysis."
            action={
              <Button
                intent={Intent.PRIMARY}
                icon="folder-new"
                text="Open Image & Project Manager"
                onClick={() => openPlatformModule("module-01")}
              />
            }
          />
        </Card>
      )}

      {activeProjectId !== "" && sessions.length > 0 && (
        <TemporalComparePanel projectId={activeProjectId} sessions={sessions} />
      )}

      {projects.length > 0 && sessions.length === 0 && !loadingSessions && (
        <Card className="m10-panel m10-state">
          <NonIdealState
            icon="timeline-events"
            title="No flight sessions in this project"
            description="Add flight sessions with timestamped aerial frames to organize observation dates and compare survey periods."
            action={
              <Button
                intent={Intent.PRIMARY}
                icon="plus"
                text="Manage Flight Sessions"
                onClick={() => openPlatformModule("module-01")}
              />
            }
          />
        </Card>
      )}

      {selectedSession && (
        <div className="m10-grid">
          <section className="m10-panel m10-panel--periods" aria-labelledby="m10-periods-heading">
            <div className="m10-panel__head">
              <div>
                <h2 id="m10-periods-heading" className="m10-panel__title">
                  Observation Periods
                </h2>
                <p className="m10-panel__subtitle">
                  Frames in <strong>{selectedSession.name}</strong> grouped chronologically by EXIF
                  capture date.
                </p>
              </div>
              {periods && (
                <Tag minimal round className="m10-panel__badge">
                  {periods.periods.length} date(s) · {observationCount} frame(s)
                </Tag>
              )}
            </div>

            {loadingAnalysis && !periods ? (
              <div className="m10-loading">
                <Spinner size={20} />
                <span>Reading capture timestamps and session metadata...</span>
              </div>
            ) : !periods || periods.periods.length === 0 ? (
              <NonIdealState
                icon="calendar"
                title="No timestamped frames in this session"
                description="This session has no ready frames with an EXIF capture date (DateTimeOriginal)."
              />
            ) : (
              <div className="m10-periods">
                {periods.periods.map((period) => (
                  <Card key={period.date} className="m10-period">
                    <div className="m10-period__head">
                      <span className="m10-period__date">{formatPeriodDate(period.date)}</span>
                      <Tag minimal round>
                        {period.observations.length} frame(s)
                      </Tag>
                    </div>

                    <ul className="m10-observations">
                      {period.observations.map((observation) => (
                        <li key={observation.imageId} className="m10-observation">
                          <span className="m10-observation__time">
                            {formatTime(observation.capturedAt)}
                          </span>
                          <span className="m10-observation__file" title={observation.filePath}>
                            {fileName(observation.filePath)}
                          </span>
                          <span className="m10-observation__meta">{formatGps(observation)}</span>
                          <span className="m10-observation__meta">
                            {formatAltitude(observation.altitudeM)}
                          </span>
                          <span className="m10-observation__meta">
                            {formatDimensions(observation)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </Card>
                ))}
              </div>
            )}

            {periods && periods.skipped.length > 0 && (
              <Callout
                className="m10-skipped-callout"
                intent={Intent.WARNING}
                icon="warning-sign"
                title={`${periods.skipped.length} frame(s) excluded`}
              >
                <ul className="m10-skipped">
                  {periods.skipped.map((skipped) => (
                    <li key={skipped.imageId}>
                      <span className="m10-skipped__file" title={skipped.filePath}>
                        {fileName(skipped.filePath)}
                      </span>
                      <span className="m10-skipped__reason">{skipReasonLabel(skipped.reason)}</span>
                    </li>
                  ))}
                </ul>
              </Callout>
            )}
          </section>

          <section className="m10-panel m10-panel--change" aria-labelledby="m10-change-heading">
            <div className="m10-panel__head">
              <div>
                <h2 id="m10-change-heading" className="m10-panel__title">
                  Intra-Session Date Span
                </h2>
                <p className="m10-panel__subtitle">
                  Evaluates vegetation shift within a single session whenever its frames span two or
                  more capture dates.
                </p>
              </div>
            </div>

            {loadingAnalysis && (
              <div className="m10-loading">
                <Spinner size={20} />
                <span>Evaluating intra-session dates...</span>
              </div>
            )}

            {analysisError && !loadingAnalysis && (
              <Callout intent={Intent.DANGER} icon="error" title="Session inspection failed">
                <div className="m10-error-body">
                  <span>{analysisError}</span>
                  <Button
                    small
                    text="Retry"
                    onClick={() => setReloadToken((token) => token + 1)}
                    disabled={loadingAnalysis}
                  />
                </div>
              </Callout>
            )}

            {!loadingAnalysis && !analysisError && periods && !hasEnoughPeriods && (
              <Callout intent={Intent.PRIMARY} icon="info-sign" title="Single-date flight session">
                All timestamped frames in <strong>{selectedSession.name}</strong> were captured on{" "}
                {periods.periods[0] ? formatPeriodDate(periods.periods[0].date) : "a single date"}.
                Use the <strong>Before &amp; After Comparison</strong> panel above to compare across
                multiple flight sessions.
              </Callout>
            )}

            {!loadingAnalysis && !analysisError && report && (
              <>
                <div className="m10-compare">
                  {(
                    [
                      {
                        label: "Earliest Capture Date",
                        observation: report.before,
                        coverage: report.beforeCoverage,
                      },
                      {
                        label: "Latest Capture Date",
                        observation: report.after,
                        coverage: report.afterCoverage,
                      },
                    ] as const
                  ).map(({ label, observation, coverage }) => (
                    <Card key={label} className="m10-compare__card">
                      <span className="m10-compare__label">{label}</span>
                      <strong className="m10-compare__date">
                        {formatPeriodDate(observation.capturedAt)}
                      </strong>
                      <span className="m10-compare__file" title={observation.filePath}>
                        {fileName(observation.filePath)}
                      </span>

                      <div className="m10-coverage">
                        <span className="m10-coverage__value">
                          {formatPercent(coverage.coveragePercent)}
                        </span>
                        <ProgressBar
                          stripes={false}
                          value={Math.min(1, Math.max(0, coverage.coveragePercent / 100))}
                          intent={coverage.coveragePercent >= 50 ? Intent.SUCCESS : Intent.WARNING}
                        />
                        <span className="m10-coverage__detail">
                          {coverage.vegetationPixels.toLocaleString("en-US")} of{" "}
                          {coverage.sampledPixels.toLocaleString("en-US")} sampled pixels
                        </span>
                      </div>
                    </Card>
                  ))}
                </div>

                <div className="m10-delta">
                  <span className="m10-delta__value">{formatDelta(report.change.change)}</span>
                  <span className="m10-delta__label">{directionSummary(report.change.change)}</span>
                  <span className="m10-delta__interval">
                    Observation interval: {report.intervalDays} day(s)
                  </span>
                </div>
              </>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
