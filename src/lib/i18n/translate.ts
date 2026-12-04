import { INTL_TAG, type Locale, type MessageVars } from "./types";

export type Catalog = Readonly<Record<string, string | undefined>>;

const pluralRulesCache = new Map<Locale, Intl.PluralRules>();
const integerFormatCache = new Map<Locale, Intl.NumberFormat>();

function pluralRules(locale: Locale): Intl.PluralRules {
  let rules = pluralRulesCache.get(locale);
  if (!rules) {
    rules = new Intl.PluralRules(INTL_TAG[locale]);
    pluralRulesCache.set(locale, rules);
  }
  return rules;
}

function integerFormat(locale: Locale): Intl.NumberFormat {
  let format = integerFormatCache.get(locale);
  if (!format) {
    format = new Intl.NumberFormat(INTL_TAG[locale], { maximumFractionDigits: 0 });
    integerFormatCache.set(locale, format);
  }
  return format;
}

/** Pick the message for `key`, honouring `_one` / `_other` plural forms when `count` is given. */
export function lookup(
  catalog: Catalog,
  locale: Locale,
  key: string,
  count: number | undefined,
): string | undefined {
  if (count !== undefined) {
    const form = pluralRules(locale).select(count);
    const plural = catalog[`${key}_${form}`] ?? catalog[`${key}_other`];
    if (plural !== undefined) return plural;
  }
  return catalog[key];
}

/** Replace `{name}` placeholders. Integers get locale digit grouping; everything else is `String()`. */
export function interpolate(template: string, locale: Locale, vars?: MessageVars): string {
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = vars[name];
    if (value === undefined) return match;
    if (typeof value === "number" && Number.isInteger(value)) {
      return integerFormat(locale).format(value);
    }
    return String(value);
  });
}

/**
 * Resolve a message: the active catalog first, then the fallback (English)
 * catalog, then the key itself so a missing entry is visible instead of blank.
 */
export function translateWith(
  catalogs: { readonly active: Catalog; readonly fallback: Catalog },
  locale: Locale,
  key: string,
  vars?: MessageVars,
): string {
  const count = typeof vars?.count === "number" ? vars.count : undefined;
  const template =
    lookup(catalogs.active, locale, key, count) ??
    lookup(catalogs.fallback, "en", key, count) ??
    key;
  return interpolate(template, locale, vars);
}
