import {
  useState,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useCallback,
  Component,
  type ReactNode,
  type ErrorInfo,
} from "react";
import { Button, Callout, Intent, NonIdealState } from "@blueprintjs/core";
import { listen } from "@tauri-apps/api/event";
import { BACKGROUND_TASK_EVENT, isLive, type TaskSnapshot } from "../../lib/backgroundTasks";

import { translate, useI18n, type MessageKey } from "../../lib/i18n";

import {
  type Session,
  type SessionStatus,
  commandErrorMessage,
  createSession,
  deleteSession,
  getImagesBySession,
  getSession,
  getSessionsByProject,
  isCommandError,
  updateSessionName,
  updateSessionStatus,
} from "./sessionCommands";

import { getProjectImageStats, type Project, type ProjectImageStats } from "./projectCommands";
import { fileNameOf, reportSummary, type ImportCompletion } from "./importCompletion";
import { M1_INTENT_EVENT, type M1Intent, takeM1Intent } from "./navIntent";
import { useCurrentProject } from "../../shell/currentProject";

import { calculateSessionStats, isValidUuid, parseCameraDate } from "./sessionStats";
import { useProjectQualityStats } from "./useProjectQualityStats";

import { SummaryBoxes } from "./components/SummaryBoxes";
import { CreateProjectDialog } from "./components/CreateProjectDialog";
import { SessionCard } from "./components/SessionCard";
import { SessionDetail } from "./components/SessionDetail";
import { DuplicateReviewDialog, type DuplicateReview } from "./components/DuplicateReviewDialog";
import {
  CreateSessionDialog,
  RenameSessionDialog,
  AssignImageDialog,
  DeleteSessionAlert,
} from "./components/SessionDialogs";

import "./Module01Page.css";

const PAGE_SIZE = 9;

type StatusFilter = "all" | "active" | "archived";
const DEFAULT_STATUS_FILTER: StatusFilter = "active";
const sortLabels = {
  newest: "m01.sort.newest",
  oldest: "m01.sort.oldest",
  created: "m01.sort.created",
  name: "m01.sort.name",
} as const satisfies Record<string, MessageKey>;
type SortOrder = keyof typeof sortLabels;
const sortOrders = Object.keys(sortLabels) as SortOrder[];
type View = { kind: "list" } | { kind: "detail"; sessionId: string };

interface CachedCount {
  key: string;
  count: number;
}

const COUNT_BATCH = 3;

const countKey = (session: Session) =>
  `${session.updatedAt}|${session.dateStart ?? ""}|${session.dateEnd ?? ""}`;

/**
 * Counts the stored images of every session, in parallel.
 *
 * This is the honest "how many berkas" source for the session cards: the
 * session type carries no count, and inferring one from the date range misses
 * images that have no capture time. A session whose rows cannot be read stays
 * absent from the map, and its card shows the unknown state.
 */
async function countImagesPerSession(
  sessions: Session[],
  cache: Map<string, CachedCount>,
  onProgress: (counts: Record<string, number | undefined>) => void,
  isCancelled: () => boolean,
): Promise<void> {
  const counts: Record<string, number | undefined> = {};
  const todo: Session[] = [];
  for (const session of sessions) {
    const hit = cache.get(session.id);
    if (hit && hit.key === countKey(session)) counts[session.id] = hit.count;
    else todo.push(session);
  }
  onProgress({ ...counts });

  for (let i = 0; i < todo.length; i += COUNT_BATCH) {
    if (isCancelled()) return;
    const batch = todo.slice(i, i + COUNT_BATCH);
    const results = await Promise.all(
      batch.map(async (session) => {
        try {
          return (await getImagesBySession(session.id)).length;
        } catch {
          return undefined;
        }
      }),
    );
    if (isCancelled()) return;
    batch.forEach((session, index) => {
      const count = results[index];
      counts[session.id] = count;
      if (count !== undefined) cache.set(session.id, { key: countKey(session), count });
    });
    onProgress({ ...counts });
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  }
}

function Module01PageInner() {
  const { t, locale, compareText } = useI18n();
  const { currentProject: selectedProject, setCurrentProject } = useCurrentProject();

  const projectId = selectedProject?.id ?? "";

  const [sessions, setSessions] = useState<Session[]>([]);
  const [loading, setLoading] = useState<boolean>(() =>
    Boolean(projectId && isValidUuid(projectId)),
  );
  const [busy, setBusy] = useState(false);
  const [sessionReadFailed, setSessionReadFailed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [imageStatsResult, setImageStatsResult] = useState<{
    projectId: string;
    stats: ProjectImageStats;
  }>();
  const imageStats = imageStatsResult?.projectId === projectId ? imageStatsResult.stats : undefined;
  const [imageCounts, setImageCounts] = useState<Record<string, number | undefined>>({});

  // Search, filter, and sorting
  const [searchQuery, setSearchQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>(DEFAULT_STATUS_FILTER);
  const [sortOrder, setSortOrder] = useState<SortOrder>("newest");
  const [isSortOpen, setIsSortOpen] = useState(false);
  const sortContainerRef = useRef<HTMLDivElement | null>(null);
  const [requestedPage, setCurrentPage] = useState(1);

  // Sliding indicator for filter capsule
  const activeBtnRef = useRef<HTMLButtonElement | null>(null);
  const archivedBtnRef = useRef<HTMLButtonElement | null>(null);
  const allBtnRef = useRef<HTMLButtonElement | null>(null);
  const [sliderStyle, setSliderStyle] = useState<{ left: number; width: number }>({
    left: 0,
    width: 0,
  });

  useEffect(() => {
    const target =
      statusFilter === "active"
        ? activeBtnRef.current
        : statusFilter === "archived"
          ? archivedBtnRef.current
          : allBtnRef.current;
    if (target) {
      setSliderStyle({
        left: target.offsetLeft,
        width: target.offsetWidth,
      });
    }
  }, [statusFilter, sessions.length]);

  // Close sort dropdown when clicked outside
  useEffect(() => {
    const handleClickOutside = (event: MouseEvent) => {
      if (sortContainerRef.current && !sortContainerRef.current.contains(event.target as Node)) {
        setIsSortOpen(false);
      }
    };

    if (isSortOpen) {
      document.addEventListener("mousedown", handleClickOutside);
    }
    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
    };
  }, [isSortOpen]);

  // In-page navigation (no router): list screen or a session's detail screen
  const [view, setView] = useState<View>({ kind: "list" });

  // Reset list/filter/view state whenever the globally active project changes
  // (whether selected via the navbar or via Module 1's ProjectPicker).
  const [prevProjectId, setPrevProjectId] = useState(projectId);
  if (prevProjectId !== projectId) {
    setPrevProjectId(projectId);
    setLoading(Boolean(projectId && isValidUuid(projectId)));
    setBusy(false);
    setSessionReadFailed(false);
    setError(null);
    setSearchQuery("");
    setStatusFilter(DEFAULT_STATUS_FILTER);
    setCurrentPage(1);
    setView({ kind: "list" });
    setSessions([]);
    setImageStatsResult(undefined);
    setImageCounts({});
  }

  // Dialog states
  const [isCreateOpen, setIsCreateOpen] = useState(false);
  const [isCreateProjectOpen, setIsCreateProjectOpen] = useState(false);
  const [renameTarget, setRenameTarget] = useState<Session | null>(null);
  const [assignTarget, setAssignTarget] = useState<Session | null>(null);
  const [duplicateReview, setDuplicateReview] = useState<DuplicateReview | null>(null);
  const [dialogProjectId, setDialogProjectId] = useState(projectId);
  if (dialogProjectId !== projectId) {
    setDialogProjectId(projectId);
    setAssignTarget(null);
    setDuplicateReview(null);
  }
  const pageRef = useRef<HTMLElement>(null);
  const importTrigger = useRef<HTMLElement | null>(null);
  const reviewFocus = useRef<"trigger" | "session" | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<Session | null>(null);

  // Pure React Toast notification state (with proper cleanup)
  const [toastMessage, setToastMessage] = useState<string | null>(null);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const showToast = useCallback((message: string) => {
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    setToastMessage(message);
    toastTimerRef.current = setTimeout(() => {
      setToastMessage(null);
      toastTimerRef.current = null;
    }, 2500);
  }, []);

  // Cleanup toast timer on unmount
  useEffect(() => {
    return () => {
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    };
  }, []);

  // Format friendly error message matching brief. Uses the non-hook `translate`
  // so the callback stays stable and switching language does not refetch.
  const formatError = useCallback((err: unknown): string => {
    if (isCommandError(err)) {
      if (err.code === "IMAGE_NOT_FOUND") return translate("m01.error.imageNotFound");
      if (err.code === "SESSION_NOT_FOUND") return translate("m01.error.sessionNotFound");
      if (err.code === "PROJECT_NOT_FOUND") return translate("m01.error.projectNotFound");
      if (err.code === "DB_ERROR") return translate("m01.error.db");
      return `${err.message} (${err.code})`;
    }
    return commandErrorMessage(err);
  }, []);

  // Update before passive effects or async request callbacks can use the previous selection.
  const projectIdRef = useRef(projectId);
  const imageStatsRunRef = useRef(0);
  const sessionRunRef = useRef(0);
  const countRunRef = useRef(0);
  useLayoutEffect(() => {
    projectIdRef.current = projectId;
    return () => {
      projectIdRef.current = "";
      imageStatsRunRef.current += 1;
      sessionRunRef.current += 1;
      countRunRef.current += 1;
    };
  }, [projectId]);

  const refreshImageStats = useCallback(async (pid: string) => {
    if (projectIdRef.current !== pid) return;
    const run = ++imageStatsRunRef.current;
    const isCurrent = () => projectIdRef.current === pid && run === imageStatsRunRef.current;
    setImageStatsResult(undefined);
    try {
      const stats = await getProjectImageStats(pid);
      if (isCurrent()) setImageStatsResult({ projectId: pid, stats });
    } catch {
      if (isCurrent()) setImageStatsResult(undefined);
    }
  }, []);

  useEffect(() => {
    if (!isValidUuid(projectId)) return;
    let active = true;
    const finishedTasks = new Set<string>();
    const subscription = listen<TaskSnapshot>(BACKGROUND_TASK_EVENT, ({ payload: task }) => {
      if (
        !active ||
        task.kind !== "blur_scoring" ||
        isLive(task.state) ||
        finishedTasks.has(task.id)
      ) {
        return;
      }
      finishedTasks.add(task.id);
      // Resolve membership even if the initial session list is still loading.
      void getSession(task.sessionId)
        .then((session) => {
          if (active && session.projectId === projectId) return refreshImageStats(projectId);
        })
        .catch(() => {
          // A task can outlive its session. The deletion path already refreshes the project.
        });
    });

    // Read after registration so a completion is either reflected in this read or handled above.
    void subscription
      .catch(() => {
        // The project aggregate is still available if notifications cannot be registered.
      })
      .then(() => {
        if (active) return refreshImageStats(projectId);
      });
    return () => {
      active = false;
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [projectId, refreshImageStats]);

  const countCacheRef = useRef(new Map<string, CachedCount>());
  const refreshCounts = useCallback((list: Session[], pid: string) => {
    const run = ++countRunRef.current;
    const stale = () => run !== countRunRef.current || projectIdRef.current !== pid;
    void countImagesPerSession(
      list,
      countCacheRef.current,
      (counts) => {
        if (!stale()) setImageCounts(counts);
      },
      stale,
    );
  }, []);

  // Load sessions from backend
  const fetchSessions = useCallback(
    async (pid: string, isInitial = false) => {
      if (projectIdRef.current !== pid || !isValidUuid(pid)) return;

      const run = ++sessionRunRef.current;
      const isCurrent = () => projectIdRef.current === pid && run === sessionRunRef.current;
      countRunRef.current += 1;
      if (!isInitial) setBusy(true);
      setError(null);
      // Selection already refreshes after the scoring listener is registered.
      const imageStatsRefresh = isInitial ? undefined : refreshImageStats(pid);

      try {
        const result = await getSessionsByProject(pid.trim());
        if (!isCurrent()) return;
        setSessions(result);
        setSessionReadFailed(false);
        refreshCounts(result, pid);
      } catch (err) {
        if (isCurrent()) {
          setSessionReadFailed(true);
          setError(formatError(err));
        }
      } finally {
        await imageStatsRefresh;
        if (isCurrent()) {
          setLoading(false);
          setBusy(false);
        }
      }
    },
    [formatError, refreshCounts, refreshImageStats],
  );

  // Load sessions when the project changes.
  useEffect(() => {
    let active = true;
    queueMicrotask(() => {
      if (active) void fetchSessions(projectId, true);
    });
    return () => {
      active = false;
    };
  }, [projectId, fetchSessions]);

  // Handle Project selection
  const handleSelectProject = useCallback(
    (project: Project) => {
      setCurrentProject(project);
      setSearchQuery("");
      setStatusFilter(DEFAULT_STATUS_FILTER);
      setCurrentPage(1);
      setView({ kind: "list" });
    },
    [setCurrentProject],
  );

  const applyIntent = useCallback(
    (intent: M1Intent) => {
      if (
        (intent.kind === "open-session" || intent.kind === "create-session") &&
        intent.project.id !== projectId
      ) {
        setLoading(true);
        setBusy(false);
        setSessionReadFailed(false);
        setSessions([]);
        setImageStatsResult(undefined);
        setImageCounts({});
      }
      switch (intent.kind) {
        case "select-project":
          handleSelectProject(intent.project);
          break;
        case "open-session":
          setCurrentProject(intent.project);
          setPrevProjectId(intent.project.id);
          setError(null);
          setSearchQuery("");
          setStatusFilter(DEFAULT_STATUS_FILTER);
          setCurrentPage(1);
          setView({ kind: "detail", sessionId: intent.sessionId });
          break;
        case "create-session":
          setCurrentProject(intent.project);
          setPrevProjectId(intent.project.id);
          setError(null);
          setSearchQuery("");
          setStatusFilter(DEFAULT_STATUS_FILTER);
          setCurrentPage(1);
          setView({ kind: "list" });
          setIsCreateOpen(true);
          break;
        case "create-project":
          setView({ kind: "list" });
          setIsCreateProjectOpen(true);
          break;
      }
    },
    [handleSelectProject, setCurrentProject, projectId],
  );

  useEffect(() => {
    const consume = () => {
      const intent = takeM1Intent();
      if (intent) applyIntent(intent);
    };
    queueMicrotask(consume);
    window.addEventListener(M1_INTENT_EVENT, consume);
    return () => window.removeEventListener(M1_INTENT_EVENT, consume);
  }, [applyIntent]);

  // Manual load sessions button
  const handleLoadSessions = () => {
    void fetchSessions(projectId, false);
  };

  // Create session
  const handleCreateSession = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      await createSession(projectId, name.trim() || null);
      showToast(t("m01.toast.sessionCreated"));
      setIsCreateOpen(false);
      await fetchSessions(projectId, false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      if (projectIdRef.current === projectId) setBusy(false);
    }
  };

  // Rename session
  const handleRenameSession = async (sessionId: string, newName: string) => {
    setBusy(true);
    setError(null);
    try {
      await updateSessionName(sessionId, newName);
      showToast(t("m01.toast.nameSaved"));
      setRenameTarget(null);
      await fetchSessions(projectId, false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      if (projectIdRef.current === projectId) setBusy(false);
    }
  };

  // Toggle active/archived status
  const handleToggleStatus = async (session: Session) => {
    const next: SessionStatus = session.status === "active" ? "archived" : "active";
    setBusy(true);
    setError(null);
    try {
      await updateSessionStatus(session.id, next);
      showToast(next === "archived" ? t("m01.toast.archived") : t("m01.toast.activated"));
      await fetchSessions(projectId, false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      if (projectIdRef.current === projectId) setBusy(false);
    }
  };

  const [imageRevision, setImageRevision] = useState(0);

  const refreshImages = async (imagesChanged: boolean) => {
    if (imagesChanged) setImageRevision((revision) => revision + 1);
    countCacheRef.current.clear();
    if (projectId) await fetchSessions(projectId, false);
  };

  const handleImagesChanged = async (message: string) => {
    showToast(message);
    await refreshImages(true);
  };

  const handleAssignImage = (session: Session) => {
    importTrigger.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    reviewFocus.current = null;
    setDuplicateReview(null);
    setAssignTarget(session);
  };

  const handleImportCompleted = (completion: ImportCompletion) => {
    if (!assignTarget || assignTarget.projectId !== projectId) return;
    const { report, laterBatchError } = completion;
    if (report.duplicates.length > 0) {
      setDuplicateReview({ ...completion, projectId });
    } else {
      const warnings = report.warnings.map(
        ({ source_path, reason }) => `${fileNameOf(source_path)} (${reason})`,
      );
      const failure = laterBatchError
        ? [
            t("m01.import.batchFailed", {
              name: fileNameOf(laterBatchError.sourcePath),
              error: laterBatchError.message,
            }),
          ]
        : [];
      showToast([reportSummary(report), ...warnings, ...failure].join(", "));
    }
    setAssignTarget(null);
    void refreshImages(report.imported_image_ids.length > 0);
  };

  const restoreReviewFocus = () => {
    const destination = reviewFocus.current;
    reviewFocus.current = null;
    if (!destination) return;
    const page = pageRef.current;
    const trigger = importTrigger.current;
    if (destination === "trigger" && trigger?.isConnected && page?.contains(trigger)) {
      trigger.focus();
      if (document.activeElement === trigger) return;
    }
    const fallback = page?.querySelector<HTMLElement>(
      destination === "session" ? "[data-m1-session-back]" : "[data-m1-detail-import]",
    );
    fallback?.focus();
    if (document.activeElement === fallback) return;
    const back = page?.querySelector<HTMLElement>("[data-m1-session-back]");
    (back ?? page)?.focus();
  };

  // Delete session
  const handleDeleteSession = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    setError(null);
    try {
      const outcome = await deleteSession(deleteTarget.id);
      showToast(outcome.filesLeft ? t("m01.toast.deletedFilesLeft") : t("m01.toast.deleted"));
      setDeleteTarget(null);
      await fetchSessions(projectId, false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      if (projectIdRef.current === projectId) setBusy(false);
    }
  };

  // Copy full ID to clipboard
  const handleCopyId = async (id: string) => {
    try {
      await navigator.clipboard.writeText(id);
      showToast(t("m01.toast.idCopied"));
    } catch {
      // Fallback
    }
  };

  // Search, filter, and sort handlers that reset pagination
  const handleSearchChange = (query: string) => {
    setSearchQuery(query);
    setCurrentPage(1);
  };

  const handleStatusFilterChange = (filter: StatusFilter) => {
    setStatusFilter(filter);
    setCurrentPage(1);
  };

  const handleSortOrderChange = (order: SortOrder) => {
    setSortOrder(order);
    setCurrentPage(1);
  };

  // The image stats object is replaced after every import, deletion and scoring run,
  // so it doubles as the signal to read the per-image scores again.
  const qualityStats = useProjectQualityStats(projectId, sessions, imageStats);

  // Calculate statistics across ALL sessions (labels are formatted in the UI
  // language, so `locale` is a dependency).
  const stats = useMemo(
    () => ({ ...calculateSessionStats(sessions, imageCounts), locale }),
    [sessions, imageCounts, locale],
  );

  // Filter sessions
  const filteredSessions = useMemo(() => {
    let result = [...sessions];

    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase();
      result = result.filter((s) => s.name.toLowerCase().includes(q));
    }

    if (statusFilter !== "all") {
      result = result.filter((s) => s.status === statusFilter);
    }

    result.sort((a, b) => {
      if (sortOrder === "name") return compareText(a.name, b.name);
      if (sortOrder === "created") return b.createdAt.localeCompare(a.createdAt);
      const descending = sortOrder === "newest";
      const left = descending ? a.dateEnd : a.dateStart;
      const right = descending ? b.dateEnd : b.dateStart;
      if (!left || !right) {
        if (left) return -1;
        if (right) return 1;
        return b.createdAt.localeCompare(a.createdAt);
      }
      const delta = parseCameraDate(left).getTime() - parseCameraDate(right).getTime();
      return descending ? -delta : delta;
    });

    return result;
  }, [sessions, searchQuery, statusFilter, sortOrder, compareText]);

  // Detail view: derived from `view`, so it falls back to the list when the session is gone
  const detailSession =
    view.kind === "detail" ? (sessions.find((s) => s.id === view.sessionId) ?? null) : null;

  // Pagination calculation
  const totalPages = Math.max(1, Math.ceil(filteredSessions.length / PAGE_SIZE));
  // The list can shrink under the requested page (archive, delete, refetch): clamp, don't go blank.
  const currentPage = Math.min(requestedPage, totalPages);
  const paginatedSessions = useMemo(() => {
    const startIdx = (currentPage - 1) * PAGE_SIZE;
    return filteredSessions.slice(startIdx, startIdx + PAGE_SIZE);
  }, [filteredSessions, currentPage]);

  return (
    <main
      ref={pageRef}
      tabIndex={-1}
      className="m1-page"
      aria-labelledby={detailSession ? undefined : "m1-page-heading"}
    >
      {/* Pure React Toast notification for feedback */}
      {toastMessage && (
        <div className="m1-custom-toast" role="status" aria-live="polite">
          <svg
            width="15"
            height="15"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            <polyline points="20 6 9 17 4 12" />
          </svg>
          <span>{toastMessage}</span>
        </div>
      )}

      {/* Accessible live status region */}
      <div className="visually-hidden" aria-live="polite">
        {busy ? t("m01.page.processing") : ""}
      </div>

      {/* Error banner: shared by the list and detail views */}
      {error && (
        <Callout
          intent={Intent.DANGER}
          icon="error"
          title={t("m01.page.errorTitle")}
          style={{ borderRadius: 8 }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 12,
            }}
          >
            <span>{error}</span>
            <Button small text={t("common.retry")} onClick={handleLoadSessions} disabled={busy} />
          </div>
        </Callout>
      )}

      {detailSession ? (
        <SessionDetail
          key={`${detailSession.id}-${imageRevision}`}
          session={detailSession}
          projectName={selectedProject?.name ?? ""}
          busy={busy}
          otherSessions={sessions.filter((s) => s.id !== detailSession.id)}
          onBack={() => setView({ kind: "list" })}
          onToggleStatus={(s) => {
            void handleToggleStatus(s);
          }}
          onAssignImage={handleAssignImage}
          onCopyId={(id) => {
            void handleCopyId(id);
          }}
          onImagesChanged={handleImagesChanged}
        />
      ) : (
        <>
          {/* ── 1. Page Header (White Rounded Panel) ──────────────────── */}
          <header className="m1-white-panel m1-header-panel">
            <div className="m1-header__info">
              <div className="m1-header__tag-row">
                <span className="m1-header__tag">{t("m01.page.tag")}</span>
              </div>
              <h1 id="m1-page-heading" className="m1-header__title">
                {t("m01.page.title")}
              </h1>
              <p className="m1-header__subtitle">{t("m01.page.subtitle")}</p>
            </div>

            <div className="m1-header__actions">
              <button
                type="button"
                className="m1-primary-pill-btn"
                onClick={() => setIsCreateOpen(true)}
                disabled={!selectedProject || busy}
                title={
                  !selectedProject
                    ? t("m01.page.chooseProjectFirst")
                    : t("m01.page.newSessionTitle")
                }
              >
                <svg
                  width="14"
                  height="14"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <line x1="12" y1="5" x2="12" y2="19" />
                  <line x1="5" y1="12" x2="19" y2="12" />
                </svg>
                <span>{t("m01.page.newSession")}</span>
              </button>
            </div>
          </header>

          {/* ── 2. Empat Card Berwarna di dalam Kontainer Putih ──────── */}
          {selectedProject && (
            <section className="m1-white-panel m1-summary-panel">
              <SummaryBoxes
                projectName={selectedProject.name}
                projectDescription={selectedProject.description}
                projectCreatedAt={selectedProject.createdAt}
                stats={stats}
                sessionStatus={loading ? "loading" : sessionReadFailed ? "unavailable" : "ready"}
                imageStats={imageStats}
                qualityStats={qualityStats}
              />
            </section>
          )}

          {/* ── 4. Kontainer Putih Besar: Semua Sesi + Grid Card + Pagination ── */}
          <section className="m1-white-panel m1-sessions-container">
            {/* Filter, Search & Controls Bar */}
            <div className="m1-controls-bar" aria-label={t("m01.page.controlsLabel")}>
              <div className="m1-controls-bar__left">
                <h2 className="m1-controls-bar__heading">
                  {t("m01.page.sessionList")}
                  {sessions.length > 0 && (
                    <span className="m1-controls-bar__badge m1-tabular">
                      {filteredSessions.length !== sessions.length
                        ? t("m01.page.countOf", {
                            shown: filteredSessions.length,
                            total: sessions.length,
                          })
                        : filteredSessions.length}
                    </span>
                  )}
                </h2>
              </div>

              <div className="m1-controls-bar__right">
                {/* Professional Search Bar */}
                <div className="m1-search-box">
                  <svg
                    className="m1-search-icon"
                    width="15"
                    height="15"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2.2"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    aria-hidden="true"
                  >
                    <circle cx="11" cy="11" r="8" />
                    <line x1="21" y1="21" x2="16.65" y2="16.65" />
                  </svg>
                  <input
                    type="text"
                    className="m1-search-input"
                    placeholder={t("m01.page.searchPlaceholder")}
                    value={searchQuery}
                    onChange={(e) => handleSearchChange(e.target.value)}
                    disabled={loading || sessions.length === 0}
                    aria-label={t("m01.page.searchLabel")}
                  />
                  {searchQuery && (
                    <button
                      type="button"
                      className="m1-search-clear"
                      onClick={() => handleSearchChange("")}
                      title={t("m01.page.clearSearch")}
                      aria-label={t("m01.page.clearSearchLabel")}
                    >
                      <svg
                        width="12"
                        height="12"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="2.5"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      >
                        <line x1="18" y1="6" x2="6" y2="18" />
                        <line x1="6" y1="6" x2="18" y2="18" />
                      </svg>
                    </button>
                  )}
                </div>

                {/* Professional Capsule Status Filters (dengan animasi sliding indicator) */}
                <div
                  className="m1-filter-capsule"
                  role="tablist"
                  aria-label={t("m01.page.statusFilterLabel")}
                >
                  {sliderStyle.width > 0 && (
                    <div
                      className="m1-filter-capsule__slider"
                      style={{
                        transform: `translateX(${sliderStyle.left}px)`,
                        width: `${sliderStyle.width}px`,
                      }}
                      aria-hidden="true"
                    />
                  )}
                  <button
                    ref={activeBtnRef}
                    type="button"
                    role="tab"
                    aria-selected={statusFilter === "active"}
                    className={`m1-filter-pill ${statusFilter === "active" ? "m1-filter-pill--active" : ""}`}
                    onClick={() => handleStatusFilterChange("active")}
                    disabled={loading || sessions.length === 0}
                  >
                    <span>{t("m01.status.active")}</span>
                    <span className="m1-filter-pill__count m1-tabular">{stats.activeCount}</span>
                  </button>

                  <button
                    ref={archivedBtnRef}
                    type="button"
                    role="tab"
                    aria-selected={statusFilter === "archived"}
                    className={`m1-filter-pill ${statusFilter === "archived" ? "m1-filter-pill--active" : ""}`}
                    onClick={() => handleStatusFilterChange("archived")}
                    disabled={loading || sessions.length === 0}
                  >
                    <span>{t("m01.status.archived")}</span>
                    <span className="m1-filter-pill__count m1-tabular">{stats.archivedCount}</span>
                  </button>

                  <button
                    ref={allBtnRef}
                    type="button"
                    role="tab"
                    aria-selected={statusFilter === "all"}
                    className={`m1-filter-pill ${statusFilter === "all" ? "m1-filter-pill--active" : ""}`}
                    onClick={() => handleStatusFilterChange("all")}
                    disabled={loading || sessions.length === 0}
                  >
                    <span>{t("m01.picker.all")}</span>
                    <span className="m1-filter-pill__count m1-tabular">{sessions.length}</span>
                  </button>
                </div>

                {/* Professional Sort Dropdown (Zero-jump pure dropdown) */}
                <div className="m1-sort-container" ref={sortContainerRef}>
                  <button
                    type="button"
                    className={`m1-sort-btn ${isSortOpen ? "m1-sort-btn--active" : ""}`}
                    onClick={() => setIsSortOpen((prev) => !prev)}
                    disabled={loading || sessions.length === 0}
                    title={t("m01.page.sortLabel")}
                    aria-label={t("m01.page.sortLabel")}
                    aria-haspopup="true"
                    aria-expanded={isSortOpen}
                  >
                    <svg
                      className="m1-sort-icon"
                      width="14"
                      height="14"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2.2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      <line x1="4" y1="6" x2="20" y2="6" />
                      <line x1="7" y1="12" x2="17" y2="12" />
                      <line x1="10" y1="18" x2="14" y2="18" />
                    </svg>
                    <span className="m1-sort-label">{t(sortLabels[sortOrder])}</span>
                    <svg
                      className={`m1-sort-chevron ${isSortOpen ? "m1-sort-chevron--open" : ""}`}
                      width="12"
                      height="12"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2.2"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      <polyline points="6 9 12 15 18 9" />
                    </svg>
                  </button>

                  {isSortOpen && (
                    <div className="m1-sort-dropdown-menu" role="menu">
                      {sortOrders.map((order) => (
                        <button
                          key={order}
                          type="button"
                          role="menuitem"
                          className={`m1-sort-item ${sortOrder === order ? "m1-sort-item--active" : ""}`}
                          onClick={() => {
                            handleSortOrderChange(order);
                            setIsSortOpen(false);
                          }}
                        >
                          <span className="m1-sort-check">
                            {sortOrder === order ? (
                              <svg
                                width="12"
                                height="12"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                strokeWidth="2.5"
                                strokeLinecap="round"
                                strokeLinejoin="round"
                              >
                                <polyline points="20 6 9 17 4 12" />
                              </svg>
                            ) : null}
                          </span>
                          <span>{t(sortLabels[order])}</span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>

            {/* ── Main Content / Cards List / States ─────────────────────── */}
            {loading ? (
              <div className="m1-session-grid" aria-busy="true">
                {Array.from({ length: 6 }).map((_, i) => (
                  <div key={i} className="m1-skeleton-card" />
                ))}
              </div>
            ) : !selectedProject ? (
              <div className="m1-state-container">
                <NonIdealState
                  icon="folder-open"
                  title={t("m01.page.noProjectTitle")}
                  description={t("m01.page.noProjectDescription")}
                />
              </div>
            ) : sessionReadFailed && sessions.length === 0 ? null : sessions.length === 0 ? (
              <div className="m1-state-container">
                <NonIdealState
                  icon="inbox"
                  title={t("m01.page.noSessionsTitle")}
                  description={t("m01.page.noSessionsDescription")}
                  action={
                    <button
                      type="button"
                      className="m1-state-primary-btn"
                      onClick={() => setIsCreateOpen(true)}
                    >
                      <svg
                        width="15"
                        height="15"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="2.5"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        aria-hidden="true"
                      >
                        <line x1="12" y1="5" x2="12" y2="19" />
                        <line x1="5" y1="12" x2="19" y2="12" />
                      </svg>
                      <span>{t("m01.page.createFirstSession")}</span>
                    </button>
                  }
                />
              </div>
            ) : filteredSessions.length === 0 ? (
              <div className="m1-state-container">
                <NonIdealState
                  icon="search"
                  title={t("m01.page.noMatchTitle")}
                  description={t("m01.page.noMatchDescription")}
                  action={
                    <Button
                      text={t("m01.page.resetFilter")}
                      onClick={() => {
                        handleSearchChange("");
                        handleStatusFilterChange(DEFAULT_STATUS_FILTER);
                      }}
                    />
                  }
                />
              </div>
            ) : (
              <>
                <div className="m1-session-grid" role="region" aria-label={t("m01.page.gridLabel")}>
                  {paginatedSessions.map((session) => (
                    <SessionCard
                      key={session.id}
                      session={session}
                      imageCount={imageCounts[session.id]}
                      onRename={(s) => setRenameTarget(s)}
                      onToggleStatus={(s) => {
                        void handleToggleStatus(s);
                      }}
                      onAssignImage={handleAssignImage}
                      onDelete={(s) => setDeleteTarget(s)}
                      onOpenDetail={(s) => setView({ kind: "detail", sessionId: s.id })}
                      onCopyId={(id) => {
                        void handleCopyId(id);
                      }}
                      busy={busy}
                    />
                  ))}
                  {currentPage === totalPages && (
                    <button
                      type="button"
                      className="m1-new-session-tile"
                      onClick={() => setIsCreateOpen(true)}
                      disabled={busy}
                    >
                      <span className="m1-new-session-tile__icon" aria-hidden="true">
                        <svg
                          width="20"
                          height="20"
                          viewBox="0 0 24 24"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="2.5"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        >
                          <line x1="12" y1="5" x2="12" y2="19" />
                          <line x1="5" y1="12" x2="19" y2="12" />
                        </svg>
                      </span>
                      <span>{t("m01.page.newSessionTitle")}</span>
                    </button>
                  )}
                </div>

                {/* ── Pagination (Only if > 9 sessions) ──────────────────── */}
                {filteredSessions.length > PAGE_SIZE && (
                  <nav className="m1-pagination-bar" aria-label={t("m01.page.paginationLabel")}>
                    <span className="m1-pagination-bar__info m1-tabular">
                      {t("m01.page.paginationInfo", {
                        from: (currentPage - 1) * PAGE_SIZE + 1,
                        to: Math.min(currentPage * PAGE_SIZE, filteredSessions.length),
                        total: filteredSessions.length,
                      })}
                    </span>

                    <div className="m1-pagination-bar__buttons">
                      <button
                        type="button"
                        className="m1-page-num-btn"
                        disabled={currentPage <= 1 || busy}
                        onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
                        aria-label={t("m01.page.prevPage")}
                      >
                        <span className="bp5-icon bp5-icon-chevron-left" />
                      </button>

                      {Array.from({ length: totalPages }).map((_, idx) => {
                        const pageNum = idx + 1;
                        return (
                          <button
                            key={pageNum}
                            type="button"
                            className={`m1-page-num-btn ${currentPage === pageNum ? "m1-page-num-btn--active" : ""}`}
                            onClick={() => setCurrentPage(pageNum)}
                            disabled={busy}
                          >
                            {pageNum}
                          </button>
                        );
                      })}

                      <button
                        type="button"
                        className="m1-page-num-btn"
                        disabled={currentPage >= totalPages || busy}
                        onClick={() => setCurrentPage((p) => Math.min(totalPages, p + 1))}
                        aria-label={t("m01.page.nextPage")}
                      >
                        <span className="bp5-icon bp5-icon-chevron-right" />
                      </button>
                    </div>
                  </nav>
                )}
              </>
            )}
          </section>
        </>
      )}

      {/* ── Dialogs ────────────────────────────────────────────────── */}
      <CreateProjectDialog
        isOpen={isCreateProjectOpen}
        onClose={() => setIsCreateProjectOpen(false)}
        onCreated={(project) => {
          handleSelectProject(project);
          showToast(t("m01.toast.projectCreated", { name: project.name }));
        }}
        onError={setError}
      />

      <CreateSessionDialog
        isOpen={isCreateOpen}
        onClose={() => setIsCreateOpen(false)}
        onSubmit={handleCreateSession}
        busy={busy}
      />

      <RenameSessionDialog
        key={`rename-${renameTarget?.id ?? "none"}`}
        session={renameTarget}
        isOpen={renameTarget !== null}
        onClose={() => setRenameTarget(null)}
        onSubmit={handleRenameSession}
        busy={busy}
      />

      <AssignImageDialog
        key={`assign-${assignTarget?.id ?? "none"}`}
        session={assignTarget}
        isOpen={assignTarget !== null}
        onClose={() => setAssignTarget(null)}
        onImported={handleImportCompleted}
        busy={busy}
      />

      <DuplicateReviewDialog
        review={duplicateReview}
        onClose={() => {
          reviewFocus.current = "trigger";
          setDuplicateReview(null);
        }}
        onClosed={restoreReviewFocus}
        onOpenSession={({ sessionId }) => {
          reviewFocus.current = "session";
          setView({ kind: "detail", sessionId });
          setDuplicateReview(null);
        }}
      />

      <DeleteSessionAlert
        session={deleteTarget}
        isOpen={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        onConfirm={handleDeleteSession}
        busy={busy}
      />
    </main>
  );
}

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

class Module01ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: ErrorInfo) {
    console.error("Module 01 Error:", error, errorInfo);
  }

  render() {
    if (this.state.hasError) {
      return (
        <main className="m1-page" style={{ padding: 32 }}>
          <div
            style={{
              background: "var(--surface)",
              border: "1px solid var(--danger-border)",
              borderRadius: 16,
              padding: 28,
              boxShadow: "0 10px 25px -5px rgba(0,0,0,0.05)",
            }}
          >
            <h2
              style={{
                color: "var(--danger-text)",
                margin: "0 0 12px 0",
                fontSize: 18,
                fontWeight: 700,
              }}
            >
              {translate("m01.crash.title")}
            </h2>
            <p style={{ color: "var(--text-body)", fontSize: 14, margin: "0 0 16px 0" }}>
              {translate("m01.crash.body")}
            </p>
            <pre
              style={{
                background: "var(--danger-tint)",
                color: "var(--danger-text)",
                padding: 14,
                borderRadius: 8,
                fontSize: 12,
                overflowX: "auto",
                margin: "0 0 16px 0",
              }}
            >
              {this.state.error?.message}
            </pre>
            <button
              type="button"
              onClick={() => {
                this.setState({ hasError: false, error: null });
                window.location.reload();
              }}
              style={{
                background: "var(--accent)",
                color: "var(--text-inverse)",
                border: "none",
                borderRadius: 8,
                padding: "10px 20px",
                fontWeight: 600,
                cursor: "pointer",
              }}
            >
              {translate("m01.crash.reload")}
            </button>
          </div>
        </main>
      );
    }
    return this.props.children;
  }
}

export function Module01Page() {
  return (
    <Module01ErrorBoundary>
      <Module01PageInner />
    </Module01ErrorBoundary>
  );
}
