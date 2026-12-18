import { useEffect, useRef, useState } from "react";
import {
  Button,
  ButtonGroup,
  Callout,
  Dialog,
  HTMLSelect,
  Intent,
  ProgressBar,
  Spinner,
} from "@blueprintjs/core";
import { listen } from "@tauri-apps/api/event";

import {
  abortPluginJob,
  getInstalledPlugins,
  getJobResult,
  getPluginDetails,
  getJobStatus,
  startPluginJob,
} from "../../component_plugin_manager/pluginCommands";
import type { PluginSummary, StartJobRequestDto } from "../../types/plugin";
import { listProjects, type Project } from "../module-01/projectCommands";
import {
  getImagesBySession,
  getSessionsByProject,
  type Session,
  type StoredImage,
} from "../module-01/sessionCommands";
import { listOrthoImages } from "../module-03/services/api";
import type { StoredImageMetadata } from "../module-03/types/storage";
import {
  errorMessage,
  errorSummary,
  initialProjectId,
  jobParameters,
  keptOrthoId,
  type LonLatBounds,
  parameterDefaults,
  photoBounds,
  photoFileName,
  plotInPhotoFrame,
  plotTouchesBounds,
  runIssueKind,
  type RunIssueKind,
  SKIPPED_SUFFIX,
  usableOrthos,
} from "./plotAnalytics";
import {
  analysePlotsFromOrtho,
  matchPlotPhotos,
  resolvePlotMaskChain,
  savePlotIndicators,
  type MaskChainStep,
  type PlotAnalysisProgressEvent,
  type PlotPhotoMatch,
  type PlotRecord,
  type ProducedRun,
} from "./plotCommands";
import { PlotPhotoMatches } from "./PlotPhotoMatches";
import { translate, useI18n, type MessageKey } from "../../lib/i18n";

interface JobStatusPayload {
  state?: string;
  data?: { error?: string };
}

type SourceType = "session" | "ortho";
type JobVerdict = "completed" | "failed";

/** How a polled job ended, with the Plugin Manager's error when it failed. */
interface JobOutcome {
  verdict: JobVerdict;
  error: string | null;
}

/** Callout title and colour per kind of run message. */
const RUN_ISSUE_VIEWS: Record<RunIssueKind, { title: MessageKey; intent: Intent }> = {
  skipped: { title: "m09.analyse.issueSkipped", intent: Intent.PRIMARY },
  failed: { title: "m09.analyse.issueFailed", intent: Intent.WARNING },
};

/** Note under the form: what each source does with the selected plots. */
const SOURCE_NOTES: Record<SourceType, MessageKey> = {
  ortho: "m09.analyse.noteOrtho",
  session: "m09.analyse.noteSession",
};

/**
 * FR-9.3.4 / ISU-9.4: each job sends the photo footprint as `image_bounds`
 * with the plot as `aoi`, and plots outside the footprint are skipped
 * (Module 5's proposal). Set to `false` to limit per-plot analysis to
 * orthomosaics again.
 */
const SESSION_SOURCE_ENABLED = true;

const POLL_INTERVAL_MS = 700;

const MIME_RULES: ReadonlyArray<[string, (format: string, extension: string) => boolean]> = [
  ["image/png", (format, extension) => format === "png" || extension === "png"],
  [
    "image/tiff",
    (format, extension) => format === "tiff" || extension === "tif" || extension === "tiff",
  ],
];

const mimeFor = (image: StoredImage): string => {
  const format = (image.format ?? "").toLowerCase();
  const extension = image.filePath.split(".").pop()?.toLowerCase() ?? "";
  return MIME_RULES.find(([, matches]) => matches(format, extension))?.[0] ?? "image/jpeg";
};

const JOB_VERDICTS: Record<string, JobVerdict> = {
  completed: "completed",
  failed: "failed",
  aborted: "failed",
};

/** Final outcome of a job status, or `null` as long as the job is still running. */
const readOutcome = (status: unknown): JobOutcome | null => {
  const payload = status as JobStatusPayload | null;
  const verdict: JobVerdict | undefined = JOB_VERDICTS[(payload?.state ?? "").toLowerCase()];
  return verdict === undefined ? null : { verdict, error: payload?.data?.error ?? null };
};

/** Default parameters per plugin id (schema defaults with the user's saved values). */
type ParameterDefaults = Readonly<Record<string, Readonly<Record<string, unknown>>>>;

/** Loads every plugin's default parameters; a plugin whose details fail gets none. */
const loadParameterDefaults = (plugins: readonly PluginSummary[]): Promise<ParameterDefaults> =>
  Promise.all(
    plugins.map((plugin) =>
      getPluginDetails(plugin.id)
        .then(parameterDefaults)
        .catch(() => ({}))
        .then((defaults): [string, Record<string, unknown>] => [plugin.id, defaults]),
    ),
  ).then(Object.fromEntries);

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** A plot's run on its photo: the failure or skip message (null when stored) and the photo's producer runs so far. */
interface PlotOutcome {
  failure: string | null;
  runs: ProducedRun[];
}

/** A mask producer's run: its artifacts, or why the plot cannot use them. */
interface ProducerOutcome {
  run: ProducedRun | null;
  failure: string | null;
}

/** Producer runs per photo id, carried from plot to plot so a mask is made once per photo. */
type ProducedByPhoto = Readonly<Record<string, ProducedRun[]>>;

/** Flight-session run state threaded through the plots. */
interface SessionProgress {
  failures: string[];
  produced: ProducedByPhoto;
}

/** One handler per mask-chaining step, each given its own step type. */
type ChainHandlers = {
  [K in MaskChainStep["kind"]]: (step: Extract<MaskChainStep, { kind: K }>) => Promise<PlotOutcome>;
};

/** Calls the handler of the step's kind (a lookup table instead of branching). */
const onChainStep = (handlers: ChainHandlers, step: MaskChainStep): Promise<PlotOutcome> =>
  (handlers[step.kind] as (value: MaskChainStep) => Promise<PlotOutcome>)(step);

/**
 * Runs one plugin over every selected plot, stores the resulting indicators,
 * and reports progress. The source is an orthomosaic stored in the
 * application, clipped per plot by the backend, or the flight session: each
 * plot runs on its own photo (`match_plot_photos`), placed at its footprint
 * (see `SESSION_SOURCE_ENABLED`). A plugin that consumes a vegetation mask
 * gets that mask's path (`resolve_plot_mask_chain`), made by the producer
 * plugin on the photo first when no stored whole-photo mask exists. Every
 * job gets the plugin's default parameters (`parameterDefaults`) under the
 * values the run sets itself.
 *
 * The dialog opens on the Map Explorer's active project (Issue #276); both the
 * Flight Session and the Map Orthomosaic sources can switch to another one.
 */
export function AnalysePlotsDialog({
  isOpen,
  plots,
  activeProjectId = null,
  onClose,
  onFinished,
}: {
  isOpen: boolean;
  plots: PlotRecord[];
  /** The Map Explorer's active project, selected when the dialog opens. */
  activeProjectId?: string | null;
  onClose: () => void;
  /** Called after a run with the number of plots whose indicators were stored. */
  onFinished: (successfulPlots: number) => void;
}) {
  const { t } = useI18n();
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [defaultsById, setDefaultsById] = useState<ParameterDefaults>({});
  const [projects, setProjects] = useState<Project[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [images, setImages] = useState<StoredImage[]>([]);

  const [sourceType, setSourceType] = useState<SourceType>("ortho");
  const [orthos, setOrthos] = useState<StoredImageMetadata[]>([]);
  const [orthoId, setOrthoId] = useState("");

  const [pluginId, setPluginId] = useState("");
  const [projectId, setProjectId] = useState("");
  const [sessionId, setSessionId] = useState("");
  const [photoMatches, setPhotoMatches] = useState<PlotPhotoMatch[]>([]);
  const [matchesLoading, setMatchesLoading] = useState(false);
  // Photos picked by hand for plots without an automatic match, by plot id.
  const [manualImageIds, setManualImageIds] = useState<Readonly<Record<string, string>>>({});

  const [isLoading, setIsLoading] = useState(true);
  const [isRunning, setIsRunning] = useState(false);
  const [done, setDone] = useState(0);
  const [stored, setStored] = useState(0);
  const [currentPlot, setCurrentPlot] = useState<string | null>(null);
  const [progressMessage, setProgressMessage] = useState<string | null>(null);
  const [progressPercent, setProgressPercent] = useState<number | null>(null);
  const [errors, setErrors] = useState<string[]>([]);
  const [finished, setFinished] = useState(false);

  // React refs are the one place we assign: they are React's API for values
  // that outlive renders without re-rendering (NFR-9.1.7 exception).
  const abortRef = useRef(false);
  const activeJobRef = useRef<string | null>(null);

  // Load plugins (with their default parameters) and projects when the dialog
  // opens, and select the Map Explorer's active project (Issue #276).
  useEffect(() => {
    const controller = new AbortController();
    const live = () => !controller.signal.aborted;
    const request = isOpen
      ? Promise.all([getInstalledPlugins(), listProjects()]).then(([installed, projectList]) => {
          const enabled = installed.filter((plugin) => plugin.enabled);
          return loadParameterDefaults(enabled).then(
            (defaults): [PluginSummary[], Project[], ParameterDefaults] => [
              enabled,
              projectList,
              defaults,
            ],
          );
        })
      : null;
    const apply = ([enabled, projectList, defaults]: [
      PluginSummary[],
      Project[],
      ParameterDefaults,
    ]) => {
      setPlugins(enabled);
      setDefaultsById(defaults);
      setPluginId((previous) => previous || enabled[0]?.id || "");
      setProjects(projectList);
      setProjectId(initialProjectId(activeProjectId, projectList));
      setIsLoading(false);
    };
    request?.then((loaded) => live() && apply(loaded)).catch(() => live() && setIsLoading(false));
    return () => controller.abort();
  }, [isOpen, activeProjectId]);

  // Load sessions and project-scoped orthomosaics whenever the selected project changes.
  useEffect(() => {
    const controller = new AbortController();
    const live = () => !controller.signal.aborted;
    const apply = ([loadedSessions, orthoList]: [
      Session[],
      StoredImageMetadata[] | null | undefined,
    ]) => {
      const validOrthos = usableOrthos(orthoList);
      setSessions(loadedSessions);
      setSessionId(loadedSessions[0]?.id ?? "");
      setImages([]);
      setOrthos(validOrthos);
      setOrthoId((previous) => keptOrthoId(previous, validOrthos));
    };
    const request = projectId
      ? Promise.all([getSessionsByProject(projectId), listOrthoImages(projectId)])
      : null;
    request?.then((loaded) => live() && apply(loaded)).catch(() => live() && apply([[], []]));
    return () => controller.abort();
  }, [projectId]);

  // Load analysis-ready images whenever the selected session changes.
  useEffect(() => {
    const controller = new AbortController();
    const live = () => !controller.signal.aborted;
    const apply = (usable: StoredImage[]) => setImages(usable);
    const request = sessionId ? getImagesBySession(sessionId) : null;
    request
      ?.then((loaded) => live() && apply(loaded.filter((image) => image.analysisReady !== false)))
      .catch(() => live() && apply([]));
    return () => controller.abort();
  }, [sessionId]);

  // The panel passes a new `plots` array on every render; key the lookup on the ids instead.
  const plotKey = plots.map((plot) => plot.id).join("\n");
  // Match every plot to its own photo whenever the Flight Session source or its session changes.
  useEffect(() => {
    const controller = new AbortController();
    const live = () => !controller.signal.aborted;
    const active = isOpen && sourceType === "session" && sessionId !== "" && plotKey !== "";
    const apply = (loaded: PlotPhotoMatch[]) => {
      setPhotoMatches(loaded);
      setManualImageIds({});
      setMatchesLoading(false);
    };
    const request = active
      ? (() => {
          setMatchesLoading(true);
          return matchPlotPhotos(plotKey.split("\n"), sessionId);
        })()
      : null;
    request?.then((loaded) => live() && apply(loaded)).catch(() => live() && apply([]));
    return () => controller.abort();
  }, [isOpen, sourceType, sessionId, plotKey]);

  /** The photo a plot runs on: its automatic match, or the one picked by hand. */
  const imageFor = (plot: PlotRecord): StoredImage | null => {
    const matched = photoMatches.find((entry) => entry.plotId === plot.id)?.photo ?? null;
    const imageId = matched?.imageId ?? manualImageIds[plot.id] ?? "";
    return images.find((image) => image.id === imageId) ?? null;
  };
  const selectedOrtho = orthos.find((ortho) => ortho.id === orthoId) ?? null;

  /** Default parameters of a plugin, or none when its details could not be read. */
  const defaultsOf = (id: string): Readonly<Record<string, unknown>> => defaultsById[id] ?? {};

  /** Display name of an enabled plugin, or its id when it is not enabled. */
  const pluginName = (id: string): string => plugins.find((plugin) => plugin.id === id)?.name ?? id;

  /** The selected plugin's first mask rule, when it measures a producer's mask. */
  const maskRule = plugins.find((plugin) => plugin.id === pluginId)?.consumes?.[0] ?? null;

  const canRunBySource: Record<SourceType, boolean> = {
    session: Boolean(
      pluginId &&
      SESSION_SOURCE_ENABLED &&
      !matchesLoading &&
      plots.some((plot) => imageFor(plot) !== null),
    ),
    ortho: Boolean(pluginId && selectedOrtho?.id),
  };

  const canRun = Boolean(plots.length > 0 && !isRunning && canRunBySource[sourceType]);

  /** Polls a job until it finishes; recursion replaces the polling loop. */
  const waitForJob = (jobId: string): Promise<JobOutcome> =>
    abortRef.current
      ? Promise.resolve({ verdict: "failed", error: "cancelled by user" })
      : getJobStatus(jobId)
          .then(readOutcome)
          .catch((error): JobOutcome => ({ verdict: "failed", error: errorMessage(error) }))
          .then((outcome) => outcome ?? sleep(POLL_INTERVAL_MS).then(() => waitForJob(jobId)));

  // Orthomosaic processing is handled by the native raster pipeline.
  const runOrtho = (ortho: StoredImageMetadata & { id: string }): Promise<void> => {
    setProgressMessage(translate("m09.analyse.startingClip"));
    setProgressPercent(0);
    return listen<PlotAnalysisProgressEvent>("plot-analysis-progress", (event) => {
      setProgressMessage(event.payload.message);
      setProgressPercent(event.payload.percent);
      setDone(event.payload.plotIndex);
      setCurrentPlot(event.payload.plotName);
    })
      .then((unlisten) =>
        analysePlotsFromOrtho({
          orthoId: ortho.id,
          plotIds: plots.map((plot) => plot.id),
          pluginId,
        })
          .then((outcome) => {
            setErrors(outcome.failedPlots);
            setDone(outcome.successfulPlots);
            setStored(outcome.successfulPlots);
            setFinished(true);
            onFinished(outcome.successfulPlots);
          })
          .finally(unlisten),
      )
      .catch((error) => setErrors([errorMessage(error)]))
      .finally(() => {
        setIsRunning(false);
        setProgressMessage(null);
        setProgressPercent(null);
        setCurrentPlot(null);
      });
  };

  /** Starts a job and polls it until it ends; Stop aborts it while it runs. */
  const runJob = (request: StartJobRequestDto): Promise<{ jobId: string; outcome: JobOutcome }> =>
    startPluginJob(request).then((handle) => {
      activeJobRef.current = handle.job_id;
      return waitForJob(handle.job_id).then((outcome) => {
        activeJobRef.current = null;
        return { jobId: handle.job_id, outcome };
      });
    });

  /** Reads a finished job and stores its metrics; resolves to a failure message or null. */
  const storeJobResult = (plot: PlotRecord, jobId: string): Promise<string | null> =>
    getJobResult(jobId).then((result) =>
      String(result.status).toLowerCase() === "failure"
        ? `${plot.name}: ${errorSummary(result.error ?? "plugin reported failure")}`
        : savePlotIndicators(plot.id, pluginId, jobId, result.metrics).then(() => null),
    );

  /**
   * One plugin job for one plot; resolves to a failure message or null.
   * `image_bounds` places the photo at its own footprint, so plugins that read
   * it (M4–M6) clip with the plot AOI instead of stretching the photo over it.
   * `chained` holds the mask parameters from `resolve_plot_mask_chain`.
   */
  const runPlotJob = (
    image: StoredImage,
    bounds: LonLatBounds,
    plot: PlotRecord,
    geometry: PlotRecord["geometry"],
    chained: Record<string, unknown>,
  ): Promise<string | null> => {
    setCurrentPlot(plot.name);
    return runJob({
      plugin_id: pluginId,
      session_id: image.sessionId,
      target_image_path: image.filePath,
      mime_type: mimeFor(image),
      aoi: {
        type: "geojson_polygon",
        geometry,
      },
      parameters: jobParameters(defaultsOf(pluginId), {
        ...chained,
        image_bounds: [...bounds],
      }),
    })
      .then(({ jobId, outcome }) =>
        outcome.verdict === "completed"
          ? storeJobResult(plot, jobId)
          : `${plot.name}: ${errorSummary(outcome.error ?? "plugin run failed")}`,
      )
      .catch((error) => {
        activeJobRef.current = null;
        return `${plot.name}: ${errorMessage(error)}`;
      });
  };

  /** Failure of a plot whose mask producer failed. */
  const producerFailure = (
    plot: PlotRecord,
    producerId: string,
    error: string,
  ): ProducerOutcome => ({
    run: null,
    failure: `${plot.name}: ${translate("m09.analyse.maskFailed", {
      plugin: pluginName(producerId),
      error: errorSummary(error),
    })}`,
  });

  /** The producer's artifacts from its finished job. */
  const readProducerResult = (
    plot: PlotRecord,
    producerId: string,
    jobId: string,
  ): Promise<ProducerOutcome> =>
    getJobResult(jobId).then((result) =>
      String(result.status).toLowerCase() === "failure"
        ? producerFailure(plot, producerId, result.error ?? "plugin reported failure")
        : { run: { pluginId: producerId, artifacts: result.artifacts ?? {} }, failure: null },
    );

  /**
   * Runs the mask producer on the whole photo (no AOI), placed at its
   * footprint, so its mask serves every plot on that photo.
   */
  const runProducer = (
    image: StoredImage,
    bounds: LonLatBounds,
    plot: PlotRecord,
    producerId: string,
  ): Promise<ProducerOutcome> => {
    setProgressMessage(
      translate("m09.analyse.makingMask", {
        photo: photoFileName(image),
        plugin: pluginName(producerId),
      }),
    );
    return runJob({
      plugin_id: producerId,
      session_id: image.sessionId,
      target_image_path: image.filePath,
      mime_type: mimeFor(image),
      parameters: jobParameters(defaultsOf(producerId), { image_bounds: [...bounds] }),
    })
      .then(({ jobId, outcome }) =>
        outcome.verdict === "completed"
          ? readProducerResult(plot, producerId, jobId)
          : producerFailure(plot, producerId, outcome.error ?? "plugin run failed"),
      )
      .catch((error) => {
        activeJobRef.current = null;
        return producerFailure(plot, producerId, errorMessage(error));
      })
      .finally(() => setProgressMessage(null));
  };

  /**
   * Resolves the plugin's mask inputs on this photo, running a producer first
   * when needed (recursion: each producer runs at most once per photo), then
   * runs the plugin on the plot with the mask's path.
   */
  const runWithMask = (
    image: StoredImage,
    bounds: LonLatBounds,
    plot: PlotRecord,
    geometry: PlotRecord["geometry"],
    runs: ProducedRun[],
  ): Promise<PlotOutcome> =>
    resolvePlotMaskChain(pluginId, image.id, runs)
      .then((step) =>
        onChainStep(
          {
            ready: (ready) =>
              runPlotJob(image, bounds, plot, geometry, ready.parameters).then((failure) => ({
                failure,
                runs,
              })),
            blocked: (blocked) =>
              Promise.resolve({ failure: `${plot.name}: ${blocked.reason}`, runs }),
            runProducer: (next) =>
              runProducer(image, bounds, plot, next.producerId).then((made) =>
                made.run === null
                  ? { failure: made.failure, runs }
                  : runWithMask(image, bounds, plot, geometry, [...runs, made.run]),
              ),
          },
          step,
        ),
      )
      .catch((error) => ({ failure: `${plot.name}: ${errorMessage(error)}`, runs }));

  /**
   * Plot job, or a skip message when the plot does not touch the photo footprint.
   * The plot is moved into the photo's frame first (see `plotInPhotoFrame`), where the
   * photo is the unrotated `bounds` box the plugin maps its pixels onto.
   */
  const runOrSkip = (
    image: StoredImage,
    bounds: LonLatBounds,
    plot: PlotRecord,
    runs: ProducedRun[],
  ): Promise<PlotOutcome> => {
    const framed = plotInPhotoFrame(plot, image);
    setCurrentPlot(plot.name);
    return plotTouchesBounds(framed, bounds)
      ? runWithMask(image, bounds, plot, framed.geometry, runs)
      : Promise.resolve({
          failure: `${plot.name}: not covered by this photo ${SKIPPED_SUFFIX}`,
          runs,
        });
  };

  /** Why a plot cannot run: no photo chosen (skipped), or a photo without a footprint. */
  const plotPhotoIssue = (plot: PlotRecord, image: StoredImage | null): string =>
    image === null
      ? `${plot.name}: ${translate("m09.analyse.noPhotoMatch")} ${SKIPPED_SUFFIX}`
      : `${plot.name}: ${translate("m09.analyse.noFootprint")}`;

  /** One plot on its own photo; the photo's producer runs are carried to the next plot. */
  const runSessionPlot = (
    plot: PlotRecord,
    produced: ProducedByPhoto,
  ): Promise<{ failure: string | null; produced: ProducedByPhoto }> => {
    const image = imageFor(plot);
    const bounds = image === null ? null : photoBounds(image);
    return image === null || bounds === null
      ? Promise.resolve({ failure: plotPhotoIssue(plot, image), produced })
      : runOrSkip(image, bounds, plot, produced[image.id] ?? []).then((outcome) => ({
          failure: outcome.failure,
          produced: { ...produced, [image.id]: outcome.runs },
        }));
  };

  /** Ends a flight-session run with the collected failure and skip messages. */
  const finishSession = (failures: string[]) => {
    setCurrentPlot(null);
    setIsRunning(false);
    setFinished(true);
    setErrors(failures);
    setStored(plots.length - failures.length);
    onFinished(plots.length - failures.length);
  };

  // Flight-session processing runs one plugin job per selected plot, in order, each on its photo.
  const runSession = (): Promise<void> =>
    plots
      .reduce<Promise<SessionProgress>>(
        (previous, plot, index) =>
          previous.then((progress) =>
            abortRef.current
              ? progress
              : runSessionPlot(plot, progress.produced)
                  .then(({ failure, produced }) => ({
                    failures:
                      failure === null ? progress.failures : [...progress.failures, failure],
                    produced,
                  }))
                  .finally(() => setDone(index + 1)),
          ),
        Promise.resolve({ failures: [], produced: {} }),
      )
      .then(({ failures }) => finishSession(failures));

  const runners: Record<SourceType, () => Promise<void>> = {
    ortho: () =>
      selectedOrtho?.id
        ? runOrtho({ ...selectedOrtho, id: selectedOrtho.id })
        : Promise.resolve(setIsRunning(false)),
    session: runSession,
  };

  const run = (): Promise<void> => {
    abortRef.current = false;
    setIsRunning(true);
    setFinished(false);
    setDone(0);
    setStored(0);
    setErrors([]);
    setCurrentPlot(null);
    return runners[sourceType]();
  };

  const cancel = (): Promise<void> => {
    abortRef.current = true;
    const jobId = activeJobRef.current;
    // The polling stops on abortRef even when the abort command fails.
    return jobId
      ? abortPluginJob(jobId).then(
          () => undefined,
          () => undefined,
        )
      : Promise.resolve();
  };

  const closeDialog = () => {
    void (isRunning ? cancel() : undefined);
    onClose();
  };

  const percent =
    progressPercent ?? (plots.length === 0 ? 0 : Math.round((done / plots.length) * 100));

  return (
    <Dialog
      isOpen={isOpen}
      onClose={closeDialog}
      title={t("m09.analyse.title", { count: plots.length })}
      style={{ width: 560, borderRadius: "16px" }}
      canEscapeKeyClose={!isRunning}
    >
      <div
        className="bp6-dialog-body"
        style={{
          padding: "16px 20px",
          maxHeight: 520,
          overflowY: "auto",
        }}
      >
        {isLoading && (
          <div style={{ textAlign: "center", padding: 24 }}>
            <Spinner size={28} />
          </div>
        )}
        {!isLoading && (
          <>
            <div>
              <div
                style={{
                  fontSize: 12,
                  fontWeight: 600,
                  color: "var(--text-muted)",
                  marginBottom: 6,
                }}
              >
                Plugin
              </div>
              <HTMLSelect
                fill
                value={pluginId}
                disabled={plugins.length === 0 || isRunning}
                onChange={(event) => setPluginId(event.currentTarget.value)}
                options={[
                  ...(plugins.length === 0
                    ? [{ label: t("m09.analyse.noPlugins"), value: "" }]
                    : []),
                  ...plugins.map((plugin) => ({
                    label: `${plugin.name} (${plugin.runtime_type})`,
                    value: plugin.id,
                  })),
                ]}
              />
            </div>

            <div className="bp6-label" style={{ marginTop: 12 }}>
              {t("m09.analyse.sourceMode")}
            </div>

            <ButtonGroup fill style={{ marginBottom: 12 }}>
              <Button
                text={t("m09.analyse.flightSession")}
                title={SESSION_SOURCE_ENABLED ? undefined : t("m09.analyse.sessionDisabled")}
                intent={sourceType === "session" ? Intent.PRIMARY : Intent.NONE}
                onClick={() => setSourceType("session")}
                disabled={isRunning || !SESSION_SOURCE_ENABLED}
              />
              <Button
                text={t("m09.analyse.mapOrtho")}
                intent={sourceType === "ortho" ? Intent.PRIMARY : Intent.NONE}
                onClick={() => setSourceType("ortho")}
                disabled={isRunning}
              />
            </ButtonGroup>

            {!SESSION_SOURCE_ENABLED && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                style={{ marginBottom: 12, borderRadius: 10, fontSize: 12 }}
              >
                {t("m09.analyse.orthoOnly")}
              </Callout>
            )}

            {/* Flight Session and Map Orthomosaic both read from one project (Issue #276). */}
            <div style={{ marginBottom: 12 }}>
              <div className="bp6-label">{t("plugins.target.project")}</div>
              <HTMLSelect
                fill
                value={projectId}
                disabled={projects.length === 0 || isRunning}
                onChange={(event) => {
                  setProjectId(event.currentTarget.value);
                  setSessions([]);
                  setSessionId("");
                  setImages([]);
                  setOrthos([]);
                }}
                options={projects.map((project) => ({
                  label: project.name,
                  value: project.id,
                }))}
              />
            </div>

            {sourceType === "ortho" && (
              <>
                <div className="bp6-label">
                  {t("m09.analyse.orthoCount", { count: orthos.length })}
                </div>
                <HTMLSelect
                  fill
                  value={orthoId}
                  disabled={orthos.length === 0 || isRunning}
                  placeholder={
                    orthos.length === 0 ? t("m09.analyse.noOrtho") : t("m09.analyse.selectOrtho")
                  }
                  onChange={(event) => setOrthoId(event.currentTarget.value)}
                  options={orthos.map((ortho) => ({
                    label: `${ortho.filename || ortho.id || "unnamed"} ${
                      ortho.dimensions ? `(${ortho.dimensions[0]}×${ortho.dimensions[1]} px)` : ""
                    }`,
                    value: ortho.id ?? "",
                  }))}
                />

                <div
                  style={{
                    marginTop: 6,
                    fontSize: 11,
                    color: "var(--text-muted)",
                    lineHeight: 1.4,
                  }}
                >
                  {t("m09.analyse.clipNote")}
                </div>
              </>
            )}

            {sourceType === "session" && (
              <>
                <div className="bp6-label">{t("plugins.target.session")}</div>
                <HTMLSelect
                  fill
                  value={sessionId}
                  disabled={sessions.length === 0 || isRunning}
                  placeholder={t("m09.analyse.noSessions")}
                  onChange={(event) => {
                    setSessionId(event.currentTarget.value);
                    setImages([]);
                  }}
                  options={sessions.map((session) => ({
                    label: `${session.name} (${session.dateStart?.slice(0, 10) || t("plugins.target.noDate")})`,
                    value: session.id,
                  }))}
                />

                <PlotPhotoMatches
                  plots={plots}
                  matches={photoMatches}
                  images={images}
                  manualImageIds={manualImageIds}
                  loading={matchesLoading}
                  disabled={isRunning}
                  onPick={(plotId, imageId) =>
                    setManualImageIds((previous) => ({ ...previous, [plotId]: imageId }))
                  }
                />
                {!matchesLoading && sessionId !== "" && images.length === 0 && (
                  <div style={{ marginTop: 6, fontSize: 11, color: "var(--text-muted)" }}>
                    {t("m09.analyse.noImage")}
                  </div>
                )}

                {maskRule && (
                  <Callout
                    intent={Intent.PRIMARY}
                    icon="layers"
                    style={{ marginTop: 12, borderRadius: 10, fontSize: 12 }}
                  >
                    {t("m09.analyse.maskChainNote", {
                      plugin: pluginName(pluginId),
                      producer: pluginName(maskRule.from_plugin),
                    })}
                  </Callout>
                )}
              </>
            )}

            {isRunning && (
              <div style={{ marginTop: 16 }}>
                <ProgressBar value={percent / 100} intent={Intent.PRIMARY} animate={false} />
                <div
                  style={{
                    marginTop: 6,
                    fontSize: 12,
                    color: "var(--text-muted)",
                  }}
                >
                  {progressMessage ??
                    t("m09.analyse.progress", {
                      done,
                      total: plots.length,
                      current: currentPlot ?? t("m09.analyse.starting"),
                    })}
                </div>
              </div>
            )}

            {finished && stored > 0 && (
              <Callout intent={Intent.SUCCESS} style={{ marginTop: 16, borderRadius: 10 }}>
                Indicators stored for {stored} plot{stored === 1 ? "" : "s"}.
              </Callout>
            )}

            {errors.length > 0 && (
              <Callout
                intent={RUN_ISSUE_VIEWS[runIssueKind(errors)].intent}
                title={t(RUN_ISSUE_VIEWS[runIssueKind(errors)].title)}
                style={{ marginTop: 16, borderRadius: 10 }}
              >
                <ul style={{ margin: 0, paddingLeft: 18 }}>
                  {errors.map((entry, index) => (
                    // Two plots may share a name, so the position keeps keys unique.
                    <li key={`${index}-${entry}`}>{entry}</li>
                  ))}
                </ul>
              </Callout>
            )}

            <p
              style={{
                marginTop: 16,
                marginBottom: 0,
                fontSize: 11,
                color: "var(--text-muted)",
              }}
            >
              {t(SOURCE_NOTES[sourceType])} {t("m09.analyse.replaced")}
            </p>
          </>
        )}
      </div>

      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          {isRunning && (
            <Button
              intent={Intent.DANGER}
              text={t("m09.analyse.stop")}
              minimal
              onClick={() => void cancel()}
              style={{
                borderRadius: 999,
                background: "var(--danger)",
                color: "var(--text-inverse)",
                fontWeight: 600,
                padding: "6px 16px",
                boxShadow: "none",
              }}
            />
          )}
          {!isRunning && (
            <>
              <Button
                text={t("common.close")}
                minimal
                onClick={onClose}
                style={{
                  borderRadius: 999,
                  background: "var(--surface-chip)",
                  color: "var(--text-body)",
                  fontWeight: 600,
                  padding: "6px 16px",
                  boxShadow: "none",
                }}
              />
              <Button
                minimal
                icon="play"
                text={finished ? t("m09.analyse.runAgain") : t("m09.analyse.run")}
                disabled={!canRun}
                onClick={() => void (canRun ? run() : undefined)}
                style={{
                  borderRadius: 999,
                  background: !canRun ? "var(--surface-chip)" : "var(--surface-inverse)",
                  color: !canRun ? "var(--text-subtle)" : "var(--text-inverse)",
                  fontWeight: 600,
                  padding: "6px 18px",
                  boxShadow: !canRun ? "none" : "0 2px 8px rgba(15,23,42,0.15)",
                }}
              />
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}
