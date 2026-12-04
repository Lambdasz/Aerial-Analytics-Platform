/**
 * UI localization (English default, Indonesian).
 *
 * - Components call `useI18n()` and render `t("ns.key", { var })`; the hook
 *   subscribes them to language changes, so switching re-renders in place.
 * - Non-React code (toasts, Leaflet HTML popups, helpers run at event time)
 *   calls `translate()` / `getLocale()`, which read the current language.
 * - Messages live in `locales/en/*.ts`; each `locales/id/*.ts` is typed
 *   against its English twin, so a missing translation fails `tsc`.
 */
import { useMemo, useSyncExternalStore } from "react";

import { compareText, formatDate, formatDateTime, formatNumber, formatTime } from "./format";
import { en, type EnglishKey } from "./locales/en";
import { id } from "./locales/id";
import { getLocale, setLocale, subscribeLocale } from "./store";
import { translateWith, type Catalog } from "./translate";
import { INTL_TAG, type Locale, type MessageVars, type StripPlural } from "./types";

export type MessageKey = StripPlural<EnglishKey>;
export type TFunction = (key: MessageKey, vars?: MessageVars) => string;

const CATALOGS: Readonly<Record<Locale, Catalog>> = { en, id };

export function translateIn(locale: Locale, key: MessageKey, vars?: MessageVars): string {
  return translateWith({ active: CATALOGS[locale], fallback: en }, locale, key, vars);
}

/** Translate in the current language, outside React. */
export function translate(key: MessageKey, vars?: MessageVars): string {
  return translateIn(getLocale(), key, vars);
}

export interface I18n {
  readonly locale: Locale;
  /** `Intl` tag of the active language (e.g. `en-GB`). */
  readonly intlTag: string;
  readonly t: TFunction;
  readonly setLocale: (locale: Locale) => void;
  readonly formatDate: (
    value: Date | string | number,
    options?: Intl.DateTimeFormatOptions,
  ) => string;
  readonly formatDateTime: (
    value: Date | string | number,
    options?: Intl.DateTimeFormatOptions,
  ) => string;
  readonly formatTime: (
    value: Date | string | number,
    options?: Intl.DateTimeFormatOptions,
  ) => string;
  readonly formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string;
  readonly compareText: (a: string, b: string) => number;
}

export function i18nFor(locale: Locale): I18n {
  return {
    locale,
    intlTag: INTL_TAG[locale],
    t: (key, vars) => translateIn(locale, key, vars),
    setLocale,
    formatDate: (value, options) => formatDate(locale, value, options),
    formatDateTime: (value, options) => formatDateTime(locale, value, options),
    formatTime: (value, options) => formatTime(locale, value, options),
    formatNumber: (value, options) => formatNumber(locale, value, options),
    compareText: (a, b) => compareText(locale, a, b),
  };
}

/** The translator for the current language; re-renders the caller when it changes. */
export function useI18n(): I18n {
  const locale = useSyncExternalStore(subscribeLocale, getLocale, getLocale);
  return useMemo(() => i18nFor(locale), [locale]);
}

export { getLocale, setLocale } from "./store";
export { LOCALES, DEFAULT_LOCALE, INTL_TAG, type Locale, type MessageVars } from "./types";
