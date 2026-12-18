import { LuMonitor, LuMoon, LuSun } from "react-icons/lu";

import { useI18n } from "../lib/i18n";
import { THEME_PREFERENCES, useTheme, type ThemePreference } from "../lib/theme";

const ICONS = { system: LuMonitor, light: LuSun, dark: LuMoon } as const;

/** Top-bar theme picker: Light, Dark, or follow the system. Persisted by `setThemePreference`. */
export function ThemeSwitcher() {
  const { t } = useI18n();
  const { preference, setPreference } = useTheme();
  const Icon = ICONS[preference];

  return (
    <label className="app-shell_lang" title={t("shell.theme.label")}>
      <Icon size={16} aria-hidden="true" />
      <select
        className="app-shell_lang-select"
        aria-label={t("shell.theme.label")}
        value={preference}
        onChange={(event) => setPreference(event.target.value as ThemePreference)}
      >
        {THEME_PREFERENCES.map((option) => (
          <option key={option} value={option}>
            {t(`shell.theme.${option}`)}
          </option>
        ))}
      </select>
    </label>
  );
}
