import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon, type IconName } from "@blueprintjs/core";

import { useNow } from "../../hooks/useNow";
import { isLive, type TaskSnapshot, type TaskState } from "../../lib/backgroundTasks";
import { useI18n, type TFunction } from "../../lib/i18n";
import {
  currentWork,
  groupLabel,
  groupOf,
  metaText,
  percentOf,
  TASK_GROUPS,
  taskTitle,
  type TaskGroup,
} from "./backgroundTaskFormat";

type Props = {
  tasks: TaskSnapshot[];
  canClear: boolean;
  onCancel: (taskId: string) => void;
  onRetry: (sessionId: string) => void;
  onClearFinished: () => void;
};

const STATE_ICON: Record<Exclude<TaskState, "running">, IconName> = {
  queued: "time",
  done: "tick",
  warn: "warning-sign",
  cancelled: "disable",
  failed: "error",
};

function StateIcon({ state }: { state: TaskState }) {
  return (
    <span className={`bt-icon bt-icon--${state}`}>
      {state === "running" ? (
        <span className="bt-spin" aria-hidden="true" />
      ) : (
        <Icon icon={STATE_ICON[state]} size={14} />
      )}
    </span>
  );
}

/**
 * Keeps something mounted for `ms` after `show` turns false, so a closing
 * animation can finish before the content is removed.
 */
function useDelayedUnmount(show: boolean, ms: number): boolean {
  const [mounted, setMounted] = useState(show);
  if (show && !mounted) setMounted(true);
  useEffect(() => {
    if (show) return;
    const timer = window.setTimeout(() => setMounted(false), ms);
    return () => window.clearTimeout(timer);
  }, [show, ms]);
  return show || mounted;
}

type CardProps = {
  task: TaskSnapshot;
  /** The clock, only for running tasks (they show elapsed time); 0 otherwise. */
  now: number;
  expanded: boolean;
  onToggle: (taskId: string) => void;
  onCancel: (taskId: string) => void;
  onRetry: (sessionId: string) => void;
  canRetry: boolean;
};

function startedAtOrder(value: string): string {
  const match = /^(.*?)(?:\.(\d+))?([+-]\d{2}:\d{2}|Z)$/.exec(value);
  return match ? `${match[1]}.${(match[2] ?? "").padEnd(9, "0")}${match[3]}` : value;
}

/**
 * One task. The header and the expanded detail are a single bordered card.
 * Memoised: with stable handlers and `now` fixed at 0 for non-running tasks,
 * only running cards re-render on the once-a-second clock tick.
 */
const TaskCard = memo(function TaskCard({
  task,
  now,
  expanded,
  onToggle,
  onCancel,
  onRetry,
  canRetry,
}: CardProps) {
  const { t } = useI18n();
  const title = taskTitle(task, t);
  const live = isLive(task.state);
  const percent = percentOf(task);
  const fill = { transform: `scaleX(${percent / 100})` };
  // Detail content exists only while open (or closing), to keep the DOM small.
  const showDetail = useDelayedUnmount(expanded, 300);
  const work = showDetail ? currentWork(task, t) : null;
  return (
    <div className={`bt-card bt-card--${task.state}${expanded ? " bt-card--open" : ""}`}>
      <div className="bt-card__head">
        <button
          type="button"
          className="bt-row"
          aria-expanded={expanded}
          aria-controls={`bt-detail-${task.id}`}
          // Hover anywhere on the row for the full, untruncated name.
          title={`${title}\n${task.sessionName}`}
          // Mouse clicks shouldn't move focus onto the row (no ring after a click);
          // keyboard focus and Enter/Space still work as usual.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onToggle(task.id)}
        >
          <StateIcon state={task.state} />
          <span className="bt-row__body">
            <span className="bt-row__title">{title}</span>
            <span className="bt-row__scope">{task.sessionName}</span>
            {task.state === "running" && (
              <span
                className="bt-track"
                role="progressbar"
                aria-label={title}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={percent}
              >
                <span className="bt-track__fill" style={fill} />
              </span>
            )}
            <span className={`bt-row__meta${task.state === "warn" ? " bt-row__meta--warn" : ""}`}>
              {metaText(task, now, t)}
            </span>
          </span>
          <Icon
            icon="chevron-down"
            size={14}
            className={`bt-chev${expanded ? " bt-chev--open" : ""}`}
          />
        </button>
        {live && (
          <button
            type="button"
            className="bt-ghost bt-ghost--icon"
            aria-label={t("tasks.cancelTask", { title: title.toLowerCase() })}
            title={t("tasks.cancelTask", { title: title.toLowerCase() })}
            onClick={() => onCancel(task.id)}
          >
            <Icon icon="cross" size={14} />
          </button>
        )}
        {!live && canRetry && task.kind === "blur_scoring" && task.state === "failed" && (
          <button type="button" className="bt-ghost" onClick={() => onRetry(task.sessionId)}>
            {t("common.retry")}
          </button>
        )}
      </div>
      {/* Always present so its height can animate; `inert` keeps it out of reach when closed. */}
      <div className="bt-detail-wrap" id={`bt-detail-${task.id}`} inert={!expanded}>
        <div className="bt-detail-clip">
          {work && (
            <div className="bt-detail">
              <span className="bt-detail__label">{t("tasks.currentWork")}</span>
              <div className="bt-detail__line">
                <span className="bt-detail__title">{work.title}</span>
                {task.state === "running" && <span className="bt-detail__pct">{percent}%</span>}
              </div>
              <span className="bt-detail__sub">{work.sub}</span>
              {task.state === "running" && (
                <span className="bt-track bt-track--thin" aria-hidden="true">
                  <span className="bt-track__fill" style={fill} />
                </span>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
});

/** One pass over the tasks: grouped, counted, and the first live one found. */
function organize(tasks: TaskSnapshot[]) {
  const groups: Record<TaskGroup, TaskSnapshot[]> = { running: [], queued: [], finished: [] };
  let running = 0;
  let queued = 0;
  let failed = 0;
  let finished = 0;
  let firstLiveId: string | null = null;
  for (const task of tasks) {
    groups[groupOf(task.state)].push(task);
    if (firstLiveId === null && isLive(task.state)) firstLiveId = task.id;
    if (task.state === "running") running += 1;
    else if (task.state === "queued") queued += 1;
    else {
      finished += 1;
      if (task.state === "failed") failed += 1;
    }
  }
  return { groups, running, queued, failed, finished, firstLiveId };
}

/** Screen-reader summary. Changes only when a task changes state, not on progress. */
function spokenSummary(
  counts: {
    running: number;
    queued: number;
    failed: number;
    finished: number;
  },
  t: TFunction,
) {
  const { running, queued, failed, finished } = counts;
  const parts: string[] = [];
  if (running > 0) parts.push(t("tasks.count.running", { count: running }));
  if (queued > 0) parts.push(t("tasks.count.queued", { count: queued }));
  if (failed > 0) parts.push(t("tasks.count.failed", { count: failed }));
  if (finished - failed > 0) parts.push(t("tasks.count.finished", { count: finished - failed }));
  return parts.length > 0 ? parts.join(", ") : t("tasks.empty.title");
}

/**
 * Sidebar section listing every background task in Running / Queued / Finished
 * groups. Sits at the bottom of the sidebar; grows with its content but never
 * past the space under the menu, then the list scrolls.
 */
export function BackgroundTaskPanel({
  tasks,
  canClear,
  onCancel,
  onRetry,
  onClearFinished,
}: Props) {
  // `undefined` until the user opens or closes a card; until then the first
  // live task is shown expanded so its current work is visible at once.
  const { t } = useI18n();
  const [chosenId, setChosenId] = useState<string | null | undefined>(undefined);

  const organized = useMemo(() => organize(tasks), [tasks]);
  const latestBlurTaskBySession = useMemo(() => {
    const latest = new Map<string, TaskSnapshot>();
    for (const task of tasks) {
      if (task.kind !== "blur_scoring") continue;
      const current = latest.get(task.sessionId);
      if (!current || startedAtOrder(task.startedAt) > startedAtOrder(current.startedAt)) {
        latest.set(task.sessionId, task);
      }
    }
    return latest;
  }, [tasks]);
  const liveBlurSessions = useMemo(
    () =>
      new Set(
        tasks
          .filter((task) => task.kind === "blur_scoring" && isLive(task.state))
          .map((task) => task.sessionId),
      ),
    [tasks],
  );
  const { groups, running, queued, failed, firstLiveId } = organized;
  const expandedId = chosenId === undefined ? firstLiveId : chosenId;

  const toggle = useCallback(
    (taskId: string) => {
      setChosenId((previous) => {
        const current = previous === undefined ? firstLiveId : previous;
        return current === taskId ? null : taskId;
      });
    },
    [firstLiveId],
  );

  // Latest-callback ref, so cards get a handler that never changes identity.
  const cancelRef = useRef(onCancel);
  useEffect(() => {
    cancelRef.current = onCancel;
  });
  const cancel = useCallback((taskId: string) => cancelRef.current(taskId), []);
  const retryRef = useRef(onRetry);
  useEffect(() => {
    retryRef.current = onRetry;
  });
  const retry = useCallback((sessionId: string) => retryRef.current(sessionId), []);

  const active = running + queued;
  // Ticks once a second only while something is running, for the elapsed time.
  const now = useNow(running > 0);
  // No pill for an empty list: the body already says there is nothing.
  const pill =
    active > 0
      ? t("tasks.pill.active", { count: active })
      : tasks.length > 0
        ? t("tasks.pill.finished")
        : null;
  const summary = spokenSummary(organized, t);

  return (
    <section className="bt-section" aria-label={t("tasks.heading")}>
      <p className="bt-sr" role="status">
        {summary}
      </p>

      <div className="bt-section__head">
        <div className="bt-section__bar">
          <h2 className="bt-section__title">
            {t("tasks.heading")}
            <span className="bt-info">
              <button
                type="button"
                className="bt-ghost bt-ghost--icon"
                aria-label={t("tasks.aboutLabel")}
                aria-describedby="bt-info-tip"
              >
                <span className="bt-info__badge" aria-hidden="true">
                  i
                </span>
              </button>
              <span id="bt-info-tip" role="tooltip" className="bt-info__tip">
                {t("tasks.aboutTip")}
              </span>
            </span>
          </h2>
          <div className="bt-section__tools">
            {canClear && (
              <button
                type="button"
                className="bt-ghost bt-ghost--icon"
                aria-label={t("tasks.clearFinished")}
                title={t("tasks.clearFinished")}
                onClick={onClearFinished}
              >
                <Icon icon="trash" size={14} />
              </button>
            )}
          </div>
        </div>
        {(pill || failed > 0) && (
          <div className="bt-section__pills">
            {pill && (
              <span className={`bt-pill${active > 0 ? " bt-pill--accent" : ""}`}>{pill}</span>
            )}
            {failed > 0 && (
              <span className="bt-pill bt-pill--danger">
                {t("tasks.count.failed", { count: failed })}
              </span>
            )}
          </div>
        )}
      </div>

      <div className="bt-section__list">
        {tasks.length === 0 ? (
          <div className="bt-empty">
            <span className="bt-zzz" aria-hidden="true">
              <span>z</span>
              <span>z</span>
              <span>Z</span>
            </span>
            <span className="bt-empty__title">{t("tasks.empty.title")}</span>
            <span className="bt-empty__sub">{t("tasks.empty.sub")}</span>
          </div>
        ) : (
          TASK_GROUPS.map((group) =>
            groups[group].length === 0 ? null : (
              <div key={group}>
                <div className="bt-group">{groupLabel(group, t)}</div>
                {groups[group].map((task) => (
                  <TaskCard
                    key={task.id}
                    task={task}
                    now={task.state === "running" ? now : 0}
                    expanded={expandedId === task.id}
                    onToggle={toggle}
                    onCancel={cancel}
                    onRetry={retry}
                    canRetry={
                      task.kind === "blur_scoring" &&
                      latestBlurTaskBySession.get(task.sessionId)?.id === task.id &&
                      !liveBlurSessions.has(task.sessionId)
                    }
                  />
                ))}
              </div>
            ),
          )
        )}
      </div>
    </section>
  );
}
