import { useSyncExternalStore } from "react";

/** What the user picked in the top bar. `system` follows the OS setting. */
export type ThemePreference = "system" | "light" | "dark";
/** The theme actually drawn: the preference with `system` resolved. */
export type Theme = "light" | "dark";

export const THEME_PREFERENCES: readonly ThemePreference[] = ["system", "light", "dark"];

const THEME_STORAGE_KEY = "aap_theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

/** Parse a stored value; anything unknown falls back to `system`. */
export function parseThemePreference(raw: string | null | undefined): ThemePreference {
  return THEME_PREFERENCES.find((value) => value === raw) ?? "system";
}

/** Resolve a preference against the OS setting. */
export function resolveTheme(preference: ThemePreference, systemDark: boolean): Theme {
  if (preference === "system") return systemDark ? "dark" : "light";
  return preference;
}

function readStoredPreference(): ThemePreference {
  try {
    return parseThemePreference(window.localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return "system";
  }
}

function writeStoredPreference(preference: ThemePreference): void {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, preference);
  } catch {
    // Private mode / quota: the choice just won't survive a restart.
  }
}

function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia(DARK_QUERY).matches
    : false;
}

/**
 * Put the theme on the document: `data-theme` drives `src/styles/tokens.css`,
 * and `bp6-dark` on <body> switches Blueprint's own components (portals
 * render into <body>, so dialogs and popovers follow too).
 */
function applyTheme(theme: Theme): void {
  if (typeof document === "undefined") return;
  document.documentElement.dataset.theme = theme;
  document.body?.classList.toggle("bp6-dark", theme === "dark");
}

let preference: ThemePreference = typeof window === "undefined" ? "system" : readStoredPreference();
let theme: Theme = resolveTheme(preference, systemPrefersDark());
const listeners = new Set<() => void>();

function update(): void {
  const next = resolveTheme(preference, systemPrefersDark());
  theme = next;
  applyTheme(next);
  listeners.forEach((listener) => listener());
}

if (typeof window !== "undefined") {
  applyTheme(theme);
  window.matchMedia?.(DARK_QUERY).addEventListener?.("change", update);
}

/** The theme being drawn right now. Safe outside React. */
export function getTheme(): Theme {
  return theme;
}

/** The user's stored choice. */
export function getThemePreference(): ThemePreference {
  return preference;
}

/** Change the theme preference, persist it, and re-render subscribers. */
export function setThemePreference(next: ThemePreference): void {
  if (next === preference) return;
  preference = next;
  writeStoredPreference(next);
  update();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** React hook: the preference, the resolved theme, and a setter. */
export function useTheme(): {
  preference: ThemePreference;
  theme: Theme;
  setPreference: (next: ThemePreference) => void;
} {
  const current = useSyncExternalStore(subscribe, () => `${preference}:${theme}`);
  const [pref, resolved] = current.split(":") as [ThemePreference, Theme];
  return { preference: pref, theme: resolved, setPreference: setThemePreference };
}
