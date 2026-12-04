import { LuLanguages } from "react-icons/lu";

import { LOCALES, useI18n, type Locale } from "../lib/i18n";

/** Top-bar language picker. The choice is persisted by `setLocale`. */
export function LanguageSwitcher() {
  const { t, locale, setLocale } = useI18n();

  return (
    <label className="app-shell_lang" title={t("shell.lang.label")}>
      <LuLanguages size={16} aria-hidden="true" />
      <select
        className="app-shell_lang-select"
        aria-label={t("shell.lang.label")}
        value={locale}
        onChange={(event) => setLocale(event.target.value as Locale)}
      >
        {LOCALES.map((option) => (
          <option key={option} value={option}>
            {t(`shell.lang.${option}`)}
          </option>
        ))}
      </select>
    </label>
  );
}
