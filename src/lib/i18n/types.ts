/** Languages the UI ships in. English is the default. */
export type Locale = "en" | "id";

export const LOCALES: readonly Locale[] = ["en", "id"];

export const DEFAULT_LOCALE: Locale = "en";

/** BCP 47 tag handed to `Intl` for each UI language (en-GB gives "4 Dec 2026"). */
export const INTL_TAG: Readonly<Record<Locale, string>> = {
  en: "en-GB",
  id: "id-ID",
};

/** Values substituted into `{name}` placeholders. */
export type MessageVars = Readonly<Record<string, string | number>>;

/**
 * Shape a translation of an English namespace must have: every key, except
 * that `_one` plural forms are optional (Indonesian has no singular form).
 */
export type Translation<T> = {
  readonly [K in keyof T as K extends `${string}_one` ? never : K]: string;
} & {
  readonly [K in keyof T as K extends `${string}_one` ? K : never]?: string;
};

/** Strip `_one` / `_other` so callers pass the base key plus a `count` var. */
export type StripPlural<K> = K extends `${infer B}_one` ? B : K extends `${infer B}_other` ? B : K;
