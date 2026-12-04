import { describe, expect, it } from "vitest";

import { localizeError } from "./errors";
import { compareText, formatDate, formatNumber } from "./format";
import { translateIn } from "./index";
import { en } from "./locales/en";
import { id } from "./locales/id";
import { parseLocale } from "./store";
import { interpolate, translateWith } from "./translate";

const placeholders = (text: string): string[] =>
  Array.from(text.matchAll(/\{(\w+)\}/g), (match) => match[1]).sort();

describe("catalogs", () => {
  it("Indonesian has every English key except optional _one plural forms", () => {
    const missing = Object.keys(en).filter((key) => !key.endsWith("_one") && !(key in id));
    expect(missing).toEqual([]);
  });

  it("Indonesian has no keys English lacks", () => {
    const extra = Object.keys(id).filter((key) => !(key in en));
    expect(extra).toEqual([]);
  });

  it("both languages use the same placeholders for each key", () => {
    const mismatched = Object.entries(id)
      .filter(([key, text]) => {
        const english = (en as Record<string, string>)[key];
        return text !== undefined && english !== undefined
          ? placeholders(text).join() !== placeholders(english).join()
          : false;
      })
      .map(([key]) => key);
    expect(mismatched).toEqual([]);
  });
});

describe("translate", () => {
  it("interpolates and groups integers per locale", () => {
    expect(interpolate("{count} files", "en", { count: 1234 })).toBe("1,234 files");
    expect(interpolate("{count} berkas", "id", { count: 1234 })).toBe("1.234 berkas");
    expect(interpolate("keep {missing}", "en", {})).toBe("keep {missing}");
  });

  it("picks English plural forms and the single Indonesian form", () => {
    expect(translateIn("en", "m01.card.fileCount", { count: 1 })).toBe("1 file");
    expect(translateIn("en", "m01.card.fileCount", { count: 3 })).toBe("3 files");
    expect(translateIn("id", "m01.card.fileCount", { count: 1 })).toBe("1 berkas");
  });

  it("falls back to English, then to the key", () => {
    const catalogs = { active: {}, fallback: { "a.b": "English" } };
    expect(translateWith(catalogs, "id", "a.b")).toBe("English");
    expect(translateWith(catalogs, "id", "x.y")).toBe("x.y");
  });

  it("switches wording with the language", () => {
    expect(translateIn("en", "common.cancel")).toBe("Cancel");
    expect(translateIn("id", "common.cancel")).toBe("Batal");
  });
});

describe("format", () => {
  it("formats dates in the UI language", () => {
    const date = new Date(2026, 11, 4);
    expect(formatDate("en", date)).toBe("4 Dec 2026");
    expect(formatDate("id", date)).toBe("4 Des 2026");
    expect(formatDate("en", "not a date")).toBe("-");
  });

  it("formats numbers in the UI language", () => {
    expect(formatNumber("en", 1234.5)).toBe("1,234.5");
    expect(formatNumber("id", 1234.5)).toBe("1.234,5");
  });

  it("sorts names naturally", () => {
    expect(["Blok 10", "Blok 2"].sort((a, b) => compareText("en", a, b))).toEqual([
      "Blok 2",
      "Blok 10",
    ]);
  });

  it("parses stored locales with English as the default", () => {
    expect(parseLocale("id")).toBe("id");
    expect(parseLocale("fr")).toBe("en");
    expect(parseLocale(null)).toBe("en");
  });
});

describe("localizeError", () => {
  it("translates known backend codes and keeps the detail where the template asks", () => {
    expect(localizeError({ code: "SESSION_NOT_FOUND", message: "session x not found" })).toBe(
      "The session was not found; it may have been deleted.",
    );
    expect(localizeError({ code: "IO_ERROR", message: "disk gone" })).toBe(
      "A file operation failed: disk gone",
    );
  });

  it("falls back to the backend message for unknown codes and plain errors", () => {
    expect(localizeError({ code: "SOMETHING_NEW", message: "boom" })).toBe("boom (SOMETHING_NEW)");
    expect(localizeError(new Error("plain"))).toBe("plain");
    expect(localizeError("text")).toBe("text");
  });
});
