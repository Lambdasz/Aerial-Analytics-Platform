import { getLocale, translate } from "../../lib/i18n";
import { formatDate, formatTime } from "../../lib/i18n/format";
import type { Session } from "./sessionCommands";

export interface SessionStats {
  totalSessions: number;
  activeCount: number;
  archivedCount: number;
  totalImages?: number;
  overallMinEpoch: number;
  overallMaxEpoch: number;
  periodLabel: string;
  durationLabel: string;
  latestSession: Session | null;
  /** Date part of the latest activity, e.g. "19 Oct 2026" (or "—"). */
  latestActivityDateLabel: string;
  /** Time part of the latest activity, e.g. "09.55" (or "" when none). */
  latestActivityTimeLabel: string;
}

/** "Capture date unknown", in the current UI language. */
export function unknownCaptureDate(): string {
  return translate("m01.stats.unknownCaptureDate");
}

export type SessionStage = 1 | 2 | 3;

export interface TimelinePosition {
  leftPercent: number;
  widthPercent: number;
}

const UUID_REGEX = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Validate UUID string format on client-side before dispatching IPC command */
export function isValidUuid(val: string): boolean {
  return UUID_REGEX.test(val.trim());
}

/** Get short 8-character ID */
export function shortId(id: string): string {
  return id.trim().slice(0, 8);
}

/**
 * Parse camera local ISO timestamp without timezone shifts.
 * SQLite/Rust stores camera local time, potentially with 9-digit fractional seconds.
 * Truncates fractional seconds to 3 digits and builds a local Date keeping camera numbers.
 */
export function parseCameraDate(isoStr: string): Date {
  if (!isoStr) return new Date();

  // Match: YYYY-MM-DD[T or space]HH:mm:ss(.fraction)?
  const match = isoStr.match(
    /^(\d{4})-(\d{2})-(\d{2})(?:[T\s](\d{2}):(\d{2})(?::(\d{2}))?(?:\.(\d+))?)?/,
  );

  if (match) {
    const [, year, month, day, hours = "0", minutes = "0", seconds = "0", fractions = "0"] = match;
    const ms = Number(fractions.slice(0, 3).padEnd(3, "0"));
    return new Date(
      Number(year),
      Number(month) - 1,
      Number(day),
      Number(hours),
      Number(minutes),
      Number(seconds),
      ms,
    );
  }

  // Fallback: strip excess fractional digits if present
  const cleaned = isoStr.replace(/(\.\d{3})\d+/, "$1");
  const parsed = new Date(cleaned);
  return Number.isNaN(parsed.getTime()) ? new Date() : parsed;
}

/**
 * Parses a timezone-aware backend timestamp (`createdAt`/`updatedAt`, UTC with a `Z` suffix) into
 * the user's local time. Unlike `parseCameraDate`, which deliberately ignores any offset because
 * camera times are naive, this honours the offset.
 */
export function parseTimestamp(isoStr: string): Date {
  const parsed = new Date(isoStr.replace(/(\.\d{3})\d+/, "$1"));
  return Number.isNaN(parsed.getTime()) ? new Date() : parsed;
}

const TIME_24H: Intl.DateTimeFormatOptions = {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
};

/** Date in the current UI language, e.g. "4 Dec 2026" / "4 Des 2026". */
function dateLabel(d: Date): string {
  return formatDate(getLocale(), d);
}

/** 24-hour clock in the current UI language ("09:55" / "09.55"). */
function timeLabel(d: Date): string {
  return formatTime(getLocale(), d, TIME_24H, "");
}

/** Format a timezone-aware backend timestamp in the user's local time. */
export function formatTimestamp(isoStr: string, includeTime = false): string {
  const d = parseTimestamp(isoStr);
  const datePart = dateLabel(d);
  return includeTime ? `${datePart}, ${timeLabel(d)}` : datePart;
}

/** Format a single camera date in the current UI language. */
export function formatSingleDate(isoStr: string, includeTime = false): string {
  try {
    const d = parseCameraDate(isoStr);
    const datePart = dateLabel(d);
    if (!includeTime) return datePart;
    return `${datePart}, ${timeLabel(d)}`;
  } catch {
    return isoStr;
  }
}

/** Format the time part of a backend timestamp (local time) as a 24-hour clock. */
export function formatSingleTime(isoStr: string): string {
  try {
    return timeLabel(parseTimestamp(isoStr));
  } catch {
    return "";
  }
}

/**
 * Human-readable age of a timestamp relative to `nowMs`, e.g. "Today" or "7 days ago".
 * Takes `nowMs` explicitly so the function stays pure.
 */
export function formatRelativeDays(isoStr: string, nowMs: number): string {
  const DAY_MS = 1000 * 60 * 60 * 24;
  const then = parseTimestamp(isoStr);
  if (Number.isNaN(then.getTime())) return "—";
  // Compare local calendar days, not elapsed 24h blocks: 23:00 yesterday is not "today".
  const startOfDay = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const days = Math.max(0, Math.round((startOfDay(new Date(nowMs)) - startOfDay(then)) / DAY_MS));
  return days === 0
    ? translate("m01.stats.today")
    : translate("m01.stats.daysAgo", { count: days });
}

/** Calendar-day span label ("N days") and date label for an inclusive [min, max] epoch range. */
function describeRange(minEpoch: number, maxEpoch: number) {
  const minDate = new Date(minEpoch);
  const maxDate = new Date(maxEpoch);
  const dayStart = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const days = Math.round((dayStart(maxDate) - dayStart(minDate)) / (1000 * 60 * 60 * 24)) + 1;
  const periodLabel =
    days === 1 ? dateLabel(minDate) : `${dateLabel(minDate)} – ${dateLabel(maxDate)}`;
  return { periodLabel, durationLabel: translate("m01.stats.days", { count: days }) };
}

/**
 * Pure calculation of statistics across all sessions.
 * Highly optimized, runs in O(N).
 *
 * `imageCounts` is the per-session count of stored rows, when the caller has
 * it. A session is "with citra" when its count is above zero; without counts
 * (or for a session the count map lacks) the date-range guess is the
 * fallback. The shooting range itself still needs real capture times, so
 * sessions whose images carry no time do not distort it.
 */
export function calculateSessionStats(
  sessions: Session[],
  imageCounts?: Record<string, number | undefined>,
): SessionStats {
  if (sessions.length === 0) {
    return {
      totalSessions: 0,
      activeCount: 0,
      archivedCount: 0,
      totalImages: undefined,
      overallMinEpoch: 0,
      overallMaxEpoch: 0,
      periodLabel: "—",
      durationLabel: translate("m01.stats.noSessions"),
      latestSession: null,
      latestActivityDateLabel: "—",
      latestActivityTimeLabel: "",
    };
  }

  let activeCount = 0;
  let archivedCount = 0;
  let overallMinEpoch = Number.POSITIVE_INFINITY;
  let overallMaxEpoch = Number.NEGATIVE_INFINITY;
  let latestSession: Session | null = null;
  let latestEndEpoch = Number.NEGATIVE_INFINITY;
  let hasImageData = false;
  let hasAnyImages = false;

  for (const session of sessions) {
    if (session.status === "active") {
      activeCount += 1;
    } else {
      archivedCount += 1;
    }

    const activityEpoch = parseTimestamp(session.updatedAt).getTime();

    const count = imageCounts?.[session.id];
    if (count === undefined ? hasImageRange(session) : count > 0) {
      hasAnyImages = true;
    }

    // The shooting range only reflects sessions with dated images.
    if (hasImageRange(session)) {
      hasImageData = true;
      overallMinEpoch = Math.min(overallMinEpoch, parseCameraDate(session.dateStart).getTime());
      overallMaxEpoch = Math.max(overallMaxEpoch, parseCameraDate(session.dateEnd).getTime());
    }

    if (activityEpoch > latestEndEpoch) {
      latestEndEpoch = activityEpoch;
      latestSession = session;
    }
  }

  const { periodLabel, durationLabel } = hasImageData
    ? describeRange(overallMinEpoch, overallMaxEpoch)
    : hasAnyImages
      ? { periodLabel: unknownCaptureDate(), durationLabel: "—" }
      : { periodLabel: translate("m01.stats.noImages"), durationLabel: "—" };

  const latestActivityDateLabel = latestSession ? formatTimestamp(latestSession.updatedAt) : "—";
  const latestActivityTimeLabel = latestSession ? formatSingleTime(latestSession.updatedAt) : "";

  return {
    totalSessions: sessions.length,
    activeCount,
    archivedCount,
    totalImages: undefined, // Backend has no image list command yet
    overallMinEpoch: hasImageData ? overallMinEpoch : 0,
    overallMaxEpoch: hasImageData ? overallMaxEpoch : 0,
    periodLabel,
    durationLabel,
    latestSession,
    latestActivityDateLabel,
    latestActivityTimeLabel,
  };
}

/**
 * Calculates percentage position and width for a session bar on the shared timeline axis.
 * Accurately positions single point-in-time sessions and extended duration sessions.
 */
export function calculateTimelinePosition(
  sessionStartEpoch: number,
  sessionEndEpoch: number,
  overallMinEpoch: number,
  overallMaxEpoch: number,
): TimelinePosition {
  const span = overallMaxEpoch - overallMinEpoch;

  // If the total project timeline span is negligible (< 30 seconds, e.g. only 1 session), show full span
  if (span < 30 * 1000) {
    return { leftPercent: 0, widthPercent: 100 };
  }

  const clampedStart = Math.max(overallMinEpoch, Math.min(overallMaxEpoch, sessionStartEpoch));
  const clampedEnd = Math.max(clampedStart, Math.min(overallMaxEpoch, sessionEndEpoch));

  const rawLeft = ((clampedStart - overallMinEpoch) / span) * 100;
  const rawWidth = ((clampedEnd - clampedStart) / span) * 100;

  // Enforce visible bar with minimum 6%
  const minWidthPercent = 6;
  const widthPercent = Math.max(
    minWidthPercent,
    Math.min(100 - rawLeft, rawWidth || minWidthPercent),
  );
  const leftPercent = Math.max(0, Math.min(100 - widthPercent, rawLeft));

  return { leftPercent, widthPercent };
}

/** Both endpoints are present when the session contains a dated image. */
export function hasImageRange(
  session: Session,
): session is Session & { dateStart: string; dateEnd: string } {
  return session.dateStart !== null && session.dateEnd !== null;
}

/**
 * Lifecycle step shown in the session card stepper:
 * 1 = Sesi dibuat, 2 = Citra ditambahkan, 3 = Selesai & diarsipkan (archived).
 *
 * `hasImages` is the caller's real count check; only callers that have no
 * count should derive it from {@link hasImageRange}.
 */
export function getSessionStage(session: Session, hasImages: boolean): SessionStage {
  if (session.status === "archived") return 3;
  // An active session is past "Sesi dibuat" by definition: it waits on images (2) or on archiving (3).
  return hasImages ? 3 : 2;
}
