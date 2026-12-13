import { getLocale, type MessageKey, type TFunction } from "../../lib/i18n";
import { formatBytes, formatTime } from "../../lib/i18n/format";
import { isLive, type TaskSnapshot, type TaskState } from "../../lib/backgroundTasks";

/** Which panel group a task state belongs to. */
export type TaskGroup = "running" | "queued" | "finished";

export const TASK_GROUPS: readonly TaskGroup[] = ["running", "queued", "finished"];

export function groupOf(state: TaskState): TaskGroup {
  if (state === "running") return "running";
  if (state === "queued") return "queued";
  return "finished";
}

export function groupLabel(group: TaskGroup, t: TFunction): string {
  return t(`tasks.group.${group}`);
}

/**
 * Titles the Rust side gives export tasks (`commands/dashboard.rs`), mapped to
 * message keys. Unknown titles are shown as sent.
 */
const EXPORT_TITLE_KEYS: Readonly<Record<string, MessageKey>> = {
  "Ekspor CSV (Hasil plugin)": "tasks.title.exportCsv",
  "Ekspor GeoJSON (Plot)": "tasks.title.exportGeojson",
  "Ekspor JSON (Ringkasan dasbor)": "tasks.title.exportJson",
  "Ekspor HTML (Laporan)": "tasks.title.exportHtml",
};

/** The task title in the UI language. */
export function taskTitle(task: Pick<TaskSnapshot, "kind" | "title">, t: TFunction): string {
  if (task.kind === "blur_scoring") return t("tasks.title.blurScoring");
  // The Rust side sends the plugin's own name, which is not translated.
  if (task.kind === "plugin_asset_download")
    return t("tasks.title.assetDownload", { name: task.title });
  const key = EXPORT_TITLE_KEYS[task.title];
  return key ? t(key) : task.title;
}

/** 24-hour local clock time in the UI language (`14:05` / `14.05`). */
export function formatClock(iso: string | null): string {
  if (!iso) return "";
  return formatTime(getLocale(), iso, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }, "");
}

/** Percent complete, 0–100, rounded. An empty task counts as 0. */
export function percentOf(task: Pick<TaskSnapshot, "done" | "total">): number {
  if (task.total <= 0) return 0;
  return Math.min(100, Math.round((task.done / task.total) * 100));
}

/**
 * How long a task has been running, in milliseconds. A finished task is
 * measured start to finish; a live one up to `now`. Never negative, and 0 when
 * a timestamp cannot be read.
 */
export function elapsedMs(
  task: Pick<TaskSnapshot, "startedAt" | "finishedAt">,
  now: number,
): number {
  const start = Date.parse(task.startedAt);
  const end = task.finishedAt ? Date.parse(task.finishedAt) : now;
  if (Number.isNaN(start) || Number.isNaN(end)) return 0;
  return Math.max(0, end - start);
}

/**
 * A duration, e.g. `1 min 12 s` / `1 menit 12 detik`. Seconds are rounded
 * down; under one second reads `less than 1 second`.
 */
export function formatDuration(ms: number, t: TFunction): string {
  const total = Math.floor(Math.max(0, ms) / 1000);
  if (total < 1) return t("tasks.duration.lessThanSecond");
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const parts: string[] = [];
  if (hours > 0) parts.push(t("tasks.duration.hours", { count: hours }));
  if (minutes > 0) parts.push(t("tasks.duration.minutes", { count: minutes }));
  // Seconds are noise once an hour has passed.
  if (seconds > 0 && hours === 0) parts.push(t("tasks.duration.seconds", { count: seconds }));
  return parts.join(" ");
}

/** ` · N DNG skipped`, or `""` when nothing was skipped. */
function skippedSuffix(task: TaskSnapshot, t: TFunction): string {
  return task.skipped > 0 ? ` · ${t("tasks.meta.dngSkipped", { count: task.skipped })}` : "";
}

/** The one-line status under a task's title. `now` is the current time in ms. */
export function metaText(task: TaskSnapshot, now: number, t: TFunction): string {
  const took = formatDuration(elapsedMs(task, now), t);
  const clock = formatClock(task.finishedAt);
  const error = task.error ?? t("tasks.meta.unknownError");
  if (task.kind === "plugin_asset_download") {
    const done = formatBytes(getLocale(), task.done);
    const total = formatBytes(getLocale(), task.total);
    switch (task.state) {
      case "queued":
        return t("tasks.meta.waiting");
      case "running":
        return t("tasks.asset.meta.running", { done, total, took });
      case "done":
      case "warn":
        return t("tasks.asset.meta.done", { total, clock });
      case "cancelled":
        return t("tasks.asset.meta.cancelled", { took });
      case "failed":
        return t("tasks.asset.meta.failed", { error });
    }
  }
  if (task.kind === "dashboard_export") {
    switch (task.state) {
      case "queued":
        return t("tasks.meta.waiting");
      case "running":
        return t("tasks.export.meta.running", { took });
      case "done":
        return t("tasks.export.meta.done", { clock });
      case "warn":
        return t("tasks.export.meta.warn", { clock });
      case "cancelled":
        return t("tasks.export.meta.cancelled", { took });
      case "failed":
        return t("tasks.export.meta.failed", { error });
    }
  }
  const skipped = skippedSuffix(task, t);
  const succeeded = Math.max(0, task.done - task.unscorable);
  if (task.kind === "plugin_batch") {
    if (task.state === "done" && task.total === 0) {
      return t("tasks.batch.meta.nothingToRun") + skipped;
    }
    const batchVars = {
      done: task.done,
      total: task.total,
      took,
      clock,
      succeeded,
      failed: task.unscorable,
      error,
    };
    switch (task.state) {
      case "queued":
        return t("tasks.meta.waiting");
      case "running":
        return t("tasks.batch.meta.running", batchVars) + skipped;
      case "done":
        return t("tasks.batch.meta.done", batchVars) + skipped;
      case "warn":
        return t("tasks.batch.meta.warn", batchVars) + skipped;
      case "cancelled":
        return t("tasks.batch.meta.cancelled", batchVars) + skipped;
      case "failed":
        return t("tasks.batch.meta.failed", batchVars);
    }
  }
  const vars = { done: task.done, total: task.total, took, clock, scored: succeeded, error };
  // A skip-only pass (standalone DNGs only, nothing queued to score) has no
  // scoring work at all, so it gets its own wording rather than "0 of 0".
  if (task.state === "done" && task.total === 0) {
    return t("tasks.blur.meta.nothingToScore") + skipped;
  }
  switch (task.state) {
    case "queued":
      return t("tasks.meta.waiting");
    case "running":
      return t("tasks.blur.meta.running", vars) + skipped;
    case "done":
      return t("tasks.blur.meta.done", vars) + skipped;
    case "warn":
      return (
        t("tasks.blur.meta.warn", { ...vars, unscorable: task.unscorable, count: task.total }) +
        skipped
      );
    case "cancelled":
      return t("tasks.blur.meta.cancelled", vars) + skipped;
    case "failed":
      return t("tasks.blur.meta.failed", vars);
  }
}

/** The "Current work" strip shown when a task card is expanded. */
export function currentWork(task: TaskSnapshot, t: TFunction): { title: string; sub: string } {
  if (task.kind === "plugin_asset_download") {
    const progress = t("tasks.asset.work.progress", {
      done: formatBytes(getLocale(), task.done),
      total: formatBytes(getLocale(), task.total),
    });
    switch (task.state) {
      case "queued":
      case "running":
        return { title: t("tasks.asset.work.running"), sub: progress };
      case "done":
      case "warn":
        return { title: t("tasks.asset.work.done"), sub: t("tasks.asset.work.doneSub") };
      case "cancelled":
        return { title: t("tasks.asset.work.cancelled"), sub: t("tasks.asset.work.cancelledSub") };
      case "failed":
        return { title: t("tasks.asset.work.failed"), sub: task.error ?? progress };
    }
  }
  if (task.kind === "dashboard_export") {
    switch (task.state) {
      case "queued":
        return { title: t("tasks.meta.waiting"), sub: t("tasks.export.work.queuedSub") };
      case "running":
        return {
          title: t("tasks.export.work.running"),
          sub: task.current ?? t("tasks.export.work.runningSub"),
        };
      case "done":
        return {
          title: t("tasks.export.work.done"),
          sub: task.current
            ? t("tasks.export.work.savedAt", { path: task.current })
            : t("tasks.export.work.doneSub"),
        };
      case "warn":
        return {
          title: t("tasks.export.work.warn"),
          sub: task.current ?? t("tasks.export.work.warnSub"),
        };
      case "cancelled":
        return {
          title: t("tasks.export.work.cancelled"),
          sub: t("tasks.export.work.cancelledSub"),
        };
      case "failed":
        return {
          title: t("tasks.export.work.failed"),
          sub: task.error ?? t("tasks.export.work.failedSub"),
        };
    }
  }

  const idle = t("tasks.blur.work.idle");

  if (task.kind === "plugin_batch") {
    const batchSkippedNote =
      task.skipped > 0 ? t("tasks.batch.work.skippedReason", { count: task.skipped }) : "";
    const withBatchSkipped = (sub: string) =>
      batchSkippedNote ? `${sub} ${batchSkippedNote}` : sub;
    switch (task.state) {
      case "queued":
        return { title: t("tasks.blur.work.queued"), sub: t("tasks.blur.work.queuedSub") };
      case "running":
        return {
          title: task.current ? task.current : t("tasks.batch.work.starting"),
          sub: withBatchSkipped(
            t("tasks.batch.work.progress", { done: task.done, total: task.total }),
          ),
        };
      case "done":
        if (task.total === 0) {
          return { title: idle, sub: batchSkippedNote };
        }
        return { title: idle, sub: withBatchSkipped(t("tasks.batch.work.doneSub")) };
      case "warn":
        return {
          title: idle,
          sub: withBatchSkipped(
            task.error
              ? t("tasks.batch.work.warnWithError", { error: task.error })
              : t("tasks.batch.work.warnSub"),
          ),
        };
      case "cancelled":
        return { title: idle, sub: withBatchSkipped(t("tasks.batch.work.cancelledSub")) };
      case "failed":
        return { title: idle, sub: task.error ?? t("tasks.batch.work.failedSub") };
    }
  }

  const skippedNote =
    task.skipped > 0 ? t("tasks.blur.work.skippedReason", { count: task.skipped }) : "";
  const withSkipped = (sub: string) => (skippedNote ? `${sub} ${skippedNote}` : sub);
  switch (task.state) {
    case "queued":
      return { title: t("tasks.blur.work.queued"), sub: t("tasks.blur.work.queuedSub") };
    case "running":
      return {
        title: task.current
          ? t("tasks.blur.work.lastScored", { name: task.current })
          : t("tasks.blur.work.starting"),
        sub: t("tasks.blur.work.progress", { done: task.done, total: task.total }),
      };
    case "done":
      if (task.total === 0) {
        // Skip-only pass: nothing was ever queued to score.
        return { title: idle, sub: skippedNote };
      }
      return { title: idle, sub: withSkipped(t("tasks.blur.work.doneSub")) };
    case "warn":
      return { title: idle, sub: withSkipped(t("tasks.blur.work.warnSub")) };
    case "cancelled":
      return { title: idle, sub: withSkipped(t("tasks.blur.work.cancelledSub")) };
    case "failed":
      return { title: idle, sub: task.error ?? t("tasks.blur.work.failedSub") };
  }
}

/** What the status bar button says, and how much is going on behind it. */
export type BarSummary = {
  text: string;
  /** No task exists at all (as opposed to every task being finished). */
  empty: boolean;
  /** The task whose progress the bar shows, if any are live. */
  primary: TaskSnapshot | null;
  /** Live tasks beyond the primary one. */
  others: number;
  failed: number;
};

export function summarize(tasks: TaskSnapshot[], t: TFunction): BarSummary {
  const live = tasks.filter((task) => isLive(task.state));
  const primary = live.find((task) => task.state === "running") ?? live[0] ?? null;
  return {
    text: primary
      ? primary.kind === "blur_scoring"
        ? t("tasks.bar.scoring", { done: primary.done, total: primary.total })
        : primary.kind === "plugin_batch"
          ? t("tasks.bar.batch", { done: primary.done, total: primary.total })
          : taskTitle(primary, t)
      : tasks.length === 0
        ? t("tasks.empty.title")
        : t("tasks.bar.allDone"),
    empty: tasks.length === 0,
    primary,
    others: live.length - (primary ? 1 : 0),
    failed: tasks.filter((task) => task.state === "failed").length,
  };
}

/** The accessible name of the status bar button. */
export function barLabel(summary: BarSummary, open: boolean, t: TFunction): string {
  const more = summary.others > 0 ? t("tasks.bar.moreTasks", { count: summary.others }) : "";
  return t(open ? "tasks.bar.labelOpen" : "tasks.bar.labelClosed", { text: summary.text, more });
}
