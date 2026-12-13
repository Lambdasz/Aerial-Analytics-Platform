import { translate } from "../../../lib/i18n";
import type { FieldDef, FieldKind } from "../types/spatialResult";

/**
 * List of reserved keys that cannot be used as custom fields
 * and are hidden from field data rows in popups.
 */
export const RESERVED_KEYS: ReadonlySet<string> = new Set([
  "image_url",
  "photo_url",
  "thumbnail_url",
  "image",
  "edited_fields",
  "source",
  "geometry",
  "properties",
  "__proto__",
  "constructor",
  "prototype",
]);

/**
 * Checks whether a key is a reserved key.
 */
export function isReservedKey(key: string): boolean {
  return RESERVED_KEYS.has(key.trim().toLowerCase());
}

/**
 * Sanitizes a string to prevent HTML injection / XSS in Leaflet popups.
 */
export function escapeHtml(unsafe: string | null | undefined): string {
  if (unsafe === null || unsafe === undefined) return "";
  return String(unsafe)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#039;");
}

/**
 * Normalizes a file name coming from user input (file input or Tauri dialog).
 * Strips path separators, control characters, and HTML meta-characters, then limits the length.
 */
export function sanitizeFileName(name: string | null | undefined): string | null {
  if (!name) return null;
  const base = name.split(/[/\\]/).pop() ?? "";
  const cleaned = Array.from(base.normalize("NFKC"))
    .filter((character) => {
      const code = character.charCodeAt(0);
      return code > 0x1f && code !== 0x7f && !'<>:"|?*'.includes(character);
    })
    .join("")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 120);
  return cleaned || null;
}

/**
 * Validates a HEX color code (exactly 3, 4, 6, or 8 HEX digits: #RGB, #RGBA, #RRGGBB, #RRGGBBAA).
 */
export function isValidHexColor(color: string): boolean {
  return /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(color.trim());
}

const CUSTOM_KEY_REGEX = /^[a-z][a-z0-9_]{0,39}$/;

/**
 * Validates the key format for a new custom field.
 * IMPORTANT NOTE: Applies only to new custom fields (`custom: true`).
 * Existing built-in plugin keys are accepted as-is.
 */
export function validateCustomFieldKey(key: string, existingKeys: string[] = []): string | null {
  const trimmed = key.trim();
  if (!trimmed) {
    return translate("m03.fv.keyRequired");
  }
  if (!CUSTOM_KEY_REGEX.test(trimmed)) {
    return translate("m03.fv.keyFormat");
  }
  if (isReservedKey(trimmed)) {
    return translate("m03.fv.keyReserved", { key: trimmed });
  }
  const lowerExisting = existingKeys.map((k) => k.toLowerCase());
  if (lowerExisting.includes(trimmed.toLowerCase())) {
    return translate("m03.fv.keyTaken", { key: trimmed });
  }
  return null;
}

/**
 * Validates a field display label (1..40 characters after trimming, plain text without HTML).
 */
export function validateFieldLabel(label: string): string | null {
  const trimmed = label.trim();
  if (!trimmed) {
    return translate("m03.fv.labelRequired");
  }
  if (trimmed.length > 40) {
    return translate("m03.fv.labelTooLong");
  }
  if (/<[^>]*>/g.test(trimmed)) {
    return translate("m03.fv.labelHtml");
  }
  return null;
}

/**
 * Validates a field unit (optional, 0..12 characters after trimming, plain text without HTML).
 */
export function validateFieldUnit(unit?: string | null): string | null {
  if (!unit) return null;
  const trimmed = unit.trim();
  if (trimmed.length > 12) {
    return translate("m03.fv.unitTooLong");
  }
  if (/<[^>]*>/g.test(trimmed)) {
    return translate("m03.fv.unitHtml");
  }
  return null;
}

/**
 * Validates the custom field quota (maximum 30 custom fields).
 * Built-in plugin fields do not count toward this quota.
 */
export function validateCustomFieldsCount(fields: FieldDef[]): string | null {
  const customCount = fields.filter((f) => f.custom).length;
  if (customCount > 30) {
    return translate("m03.fv.tooMany");
  }
  return null;
}

/**
 * Validates a property value type when edited manually.
 * Must preserve the original JSON value type (except for new custom fields).
 */
export function validatePropertyValueType(
  existingVal: unknown,
  newVal: unknown,
  kind?: FieldKind,
): string | null {
  // Reject complex/structured data
  if (typeof newVal === "object" && newVal !== null) {
    return translate("m03.fv.structured");
  }

  // Handle invalid or empty values for number/boolean
  if (kind === "number") {
    if (typeof newVal !== "number" || !Number.isFinite(newVal)) {
      return translate("m03.fv.number");
    }
    return null;
  }

  if (kind === "boolean") {
    if (typeof newVal !== "boolean") {
      return translate("m03.fv.boolean");
    }
    return null;
  }

  if (kind === "text") {
    if (typeof newVal !== "string") {
      return translate("m03.fv.text");
    }
    if (newVal.length > 200) {
      return translate("m03.fv.textTooLong");
    }
    return null;
  }

  // If kind is unspecified but an original value exists, preserve the original value type
  if (existingVal !== undefined && existingVal !== null) {
    if (typeof existingVal === "number") {
      if (typeof newVal !== "number" || !Number.isFinite(newVal)) {
        return translate("m03.fv.origNumber");
      }
    } else if (typeof existingVal === "boolean") {
      if (typeof newVal !== "boolean") {
        return translate("m03.fv.origBoolean");
      }
    } else if (typeof existingVal === "string") {
      if (typeof newVal !== "string") {
        return translate("m03.fv.origText");
      }
      if (newVal.length > 200) {
        return translate("m03.fv.textTooLong");
      }
    }
  }

  return null;
}
