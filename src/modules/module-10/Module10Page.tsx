import { useEffect, useMemo, useState } from "react";
import { Button, Callout, Card, HTMLSelect, Intent, NonIdealState, Tag } from "@blueprintjs/core";

import { useCurrentProject } from "../../shell/currentProject";
import { type Project, listProjects } from "../module-01/projectCommands";
import {
  type Session,
  commandErrorMessage,
  getSessionsByProject,
  isCommandError,
} from "../module-01/sessionCommands";
import { ObservationPeriodsGrid } from "./components/ObservationPeriodsGrid";
import { TemporalComparePanel } from "./TemporalComparePanel";
import { getObservationPeriods, getVegetationChange } from "./services/temporalApi";
import type { SessionObservationPeriods, VegetationChangeReport } from "./types/temporal";
import { openPlatformModule } from "./utils/formatters";

import "./Module10Page.css";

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
        <ObservationPeriodsGrid
          selectedSession={selectedSession}
          periods={periods}
          report={report}
          loadingAnalysis={loadingAnalysis}
          analysisError={analysisError}
          observationCount={observationCount}
          onRetry={() => setReloadToken((token) => token + 1)}
        />
      )}
    </div>
  );
}
