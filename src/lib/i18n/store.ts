import { DEFAULT_LOCALE, LOCALES, type Locale } from "./types";

export const LOCALE_STORAGE_KEY = "aap_locale";

export function parseLocale(raw: string | null | undefined): Locale {
  return LOCALES.find((locale) => locale === raw) ?? DEFAULT_LOCALE;
}

function readStoredLocale(): Locale {
  try {
    return parseLocale(window.localStorage.getItem(LOCALE_STORAGE_KEY));
  } catch {
    return DEFAULT_LOCALE;
  }
}

function writeStoredLocale(locale: Locale): void {
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Private mode / quota: the choice just won't survive a restart.
  }
}

function applyDocumentLang(locale: Locale): void {
  if (typeof document !== "undefined") document.documentElement.lang = locale;
}

let current: Locale = typeof window === "undefined" ? DEFAULT_LOCALE : readStoredLocale();
const listeners = new Set<() => void>();

applyDocumentLang(current);

/** The active UI language. Safe to call outside React (toasts, HTML popups). */
export function getLocale(): Locale {
  return current;
}

/** Switch the UI language, persist it, and re-render every subscribed component. */
export function setLocale(locale: Locale): void {
  if (locale === current) return;
  current = locale;
  writeStoredLocale(locale);
  applyDocumentLang(locale);
  listeners.forEach((listener) => listener());
}

export function subscribeLocale(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
