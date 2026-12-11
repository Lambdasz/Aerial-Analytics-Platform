import { translate, type MessageKey } from "./index";
import { en } from "./locales/en";

/** Shape the Rust side rejects `invoke()` with (`plugin_manager::error::CommandError`). */
interface CommandErrorLike {
  readonly code: string;
  readonly message: string;
}

function isCommandErrorLike(err: unknown): err is CommandErrorLike {
  return (
    typeof err === "object" &&
    err !== null &&
    typeof (err as { code?: unknown }).code === "string" &&
    typeof (err as { message?: unknown }).message === "string"
  );
}

/** The `errors.<CODE>` key for a backend error code, when one is translated. */
export function errorKeyFor(code: string): MessageKey | null {
  const key = `errors.${code}`;
  return key in en ? (key as MessageKey) : null;
}

/**
 * A backend error in the current UI language.
 *
 * Known codes get their translated sentence; templates with `{detail}` keep the
 * backend's own message as the technical detail (a path, a parameter name).
 * Unknown codes fall back to `message (CODE)`, plain errors to their message.
 */
export function localizeError(err: unknown): string {
  if (isCommandErrorLike(err)) {
    const key = errorKeyFor(err.code);
    if (key) return translate(key, { detail: err.message });
    return translate("errors.detail", { message: err.message, code: err.code });
  }
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return translate("errors.unexpected");
}
