import { INTL_TAG, type Locale } from "./types";

const dateTimeCache = new Map<string, Intl.DateTimeFormat>();
const numberCache = new Map<string, Intl.NumberFormat>();
const collatorCache = new Map<Locale, Intl.Collator>();

function dateTimeFormat(locale: Locale, options: Intl.DateTimeFormatOptions) {
  const cacheKey = `${locale}|${JSON.stringify(options)}`;
  let format = dateTimeCache.get(cacheKey);
  if (!format) {
    format = new Intl.DateTimeFormat(INTL_TAG[locale], options);
    dateTimeCache.set(cacheKey, format);
  }
  return format;
}

function numberFormat(locale: Locale, options: Intl.NumberFormatOptions) {
  const cacheKey = `${locale}|${JSON.stringify(options)}`;
  let format = numberCache.get(cacheKey);
  if (!format) {
    format = new Intl.NumberFormat(INTL_TAG[locale], options);
    numberCache.set(cacheKey, format);
  }
  return format;
}

function toDate(value: Date | string | number): Date | null {
  const date = value instanceof Date ? value : new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

export const DATE_MEDIUM: Intl.DateTimeFormatOptions = {
  day: "numeric",
  month: "short",
  year: "numeric",
};

export const DATE_TIME_MEDIUM: Intl.DateTimeFormatOptions = {
  ...DATE_MEDIUM,
  hour: "2-digit",
  minute: "2-digit",
};

export const TIME_SHORT: Intl.DateTimeFormatOptions = { hour: "2-digit", minute: "2-digit" };

/** Format a date in the UI language ("4 Dec 2026" / "4 Des 2026"). Invalid input returns `fallback`. */
export function formatDate(
  locale: Locale,
  value: Date | string | number,
  options: Intl.DateTimeFormatOptions = DATE_MEDIUM,
  fallback = "-",
): string {
  const date = toDate(value);
  return date ? dateTimeFormat(locale, options).format(date) : fallback;
}

export function formatDateTime(
  locale: Locale,
  value: Date | string | number,
  options: Intl.DateTimeFormatOptions = DATE_TIME_MEDIUM,
  fallback = "-",
): string {
  return formatDate(locale, value, options, fallback);
}

export function formatTime(
  locale: Locale,
  value: Date | string | number,
  options: Intl.DateTimeFormatOptions = TIME_SHORT,
  fallback = "-",
): string {
  return formatDate(locale, value, options, fallback);
}

/** Format a number in the UI language ("1,234.5" / "1.234,5"). */
export function formatNumber(
  locale: Locale,
  value: number,
  options: Intl.NumberFormatOptions = { maximumFractionDigits: 2 },
): string {
  return numberFormat(locale, options).format(value);
}

/** A file size in the UI language, e.g. `226.2 MB` / `226,2 MB` (1 MB = 10^6 bytes). */
export function formatBytes(locale: Locale, bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit === 0 ? 0 : 1;
  return `${formatNumber(locale, value, { minimumFractionDigits: digits, maximumFractionDigits: digits })} ${units[unit]}`;
}

/** Locale-aware string comparison for sorting by name. */
export function compareText(locale: Locale, a: string, b: string): number {
  let collator = collatorCache.get(locale);
  if (!collator) {
    collator = new Intl.Collator(INTL_TAG[locale], { numeric: true, sensitivity: "base" });
    collatorCache.set(locale, collator);
  }
  return collator.compare(a, b);
}
