/**
 * Unit test fungsi murni Modul 9 (REQUIREMENTS.md bagian 7.2: UT-1 s.d. UT-3).
 * Jalankan: `npm run test:unit`.
 */
import { describe, expect, it } from "vitest";

import {
  comparisonEntries,
  defaultDirection,
  indicatorOptionKey,
  indicatorOptions,
  indicatorStats,
  isCountIndicator,
  LOWER_IS_BETTER,
  rankEntries,
  summaryValue,
  visibleSummaryRows,
  withMember,
  type ComparisonEntry,
} from "./plotAnalytics";
import type { PlotIndicator, PlotRecord } from "./plotCommands";

// Pure function (Week 1): plot contoh dengan id tertentu.
const makePlot = (id: string): PlotRecord => ({
  id,
  projectId: "p1",
  sessionId: null,
  name: `Plot ${id}`,
  geometry: { type: "Polygon", coordinates: [] },
  sourceAoiId: null,
  areaM2: 10_000,
  areaHa: 1,
  perimeterM: 400,
  createdAt: "2026-12-01T00:00:00.000Z",
  updatedAt: "2026-12-01T00:00:00.000Z",
});

// Pure function (Week 1): baris indikator contoh.
const makeRow = (
  plotId: string,
  pluginId: string,
  indicator: string,
  value: number | null,
  unit: string | null = null,
): PlotIndicator => ({
  plotId,
  pluginId,
  executionId: null,
  indicator,
  unit,
  value,
  textValue: value === null ? "teks" : null,
  createdAt: "2026-12-01T00:00:00.000Z",
});

// Pure function (Week 1): entri perbandingan contoh.
const makeEntry = (id: string, value: number): ComparisonEntry => ({
  plot: makePlot(id),
  value,
  unit: "%",
});

// map (Week 3): ambil id plot dari hasil ranking agar mudah dibandingkan.
const ids = (entries: readonly ComparisonEntry[]): string[] => entries.map((e) => e.plot.id);

describe("UT-1 indicatorStats (FR-9.4.2)", () => {
  it("daftar kosong menghasilkan null", () => {
    expect(indicatorStats([])).toBeNull();
  });

  it("satu nilai: simpangan baku 0", () => {
    expect(indicatorStats([5])).toEqual({ count: 1, mean: 5, min: 5, max: 5, stdDev: 0 });
  });

  it("beberapa nilai sesuai hitungan manual", () => {
    // Manual: jumlah 40 / 8 = 5; jumlah kuadrat selisih 32 / 8 = 4; akar 4 = 2.
    const stats = indicatorStats([2, 4, 4, 4, 5, 5, 7, 9]);
    expect(stats?.count).toBe(8);
    expect(stats?.mean).toBe(5);
    expect(stats?.min).toBe(2);
    expect(stats?.max).toBe(9);
    expect(stats?.stdDev).toBeCloseTo(2);
  });

  it("nilai null diabaikan", () => {
    expect(indicatorStats([2, null, 4])).toEqual({ count: 2, mean: 3, min: 2, max: 4, stdDev: 1 });
  });
});

describe("UT-2 rankEntries dan defaultDirection (FR-9.6.2)", () => {
  const entries = [makeEntry("a", 40), makeEntry("b", 90), makeEntry("c", 65)];

  it("desc: nilai tertinggi lebih dulu", () => {
    expect(ids(rankEntries("desc")(entries))).toEqual(["b", "c", "a"]);
  });

  it("asc: nilai terendah lebih dulu", () => {
    expect(ids(rankEntries("asc")(entries))).toEqual(["a", "c", "b"]);
  });

  it("nilai sama tetap mengikuti urutan input (stabil)", () => {
    const ties = [makeEntry("x", 50), makeEntry("y", 50), makeEntry("z", 10)];
    expect(ids(rankEntries("desc")(ties))).toEqual(["x", "y", "z"]);
    expect(ids(rankEntries("asc")(ties))).toEqual(["z", "x", "y"]);
  });

  it("indikator LOWER_IS_BETTER default asc, lainnya desc", () => {
    expect(LOWER_IS_BETTER.has("browning_pct")).toBe(true);
    expect(defaultDirection("browning_pct")).toBe("asc");
    expect(defaultDirection("coverage_percentage")).toBe("desc");
  });

  it("input asli tidak berubah setelah diurutkan (immutability)", () => {
    const before = ids(entries);
    const ranked = rankEntries("desc")(entries);
    expect(ids(entries)).toEqual(before);
    expect(ranked).not.toBe(entries);
  });
});

describe("UT-3 indikator sama dari dua plugin (FR-9.6.3)", () => {
  const rows = [
    makeRow("a", "plugin-x", "coverage_percentage", 40, "%"),
    makeRow("a", "plugin-y", "coverage_percentage", 70, "%"),
  ];

  it("indicatorOptionKey menghasilkan dua key berbeda", () => {
    expect(indicatorOptionKey("plugin-x", "coverage_percentage")).not.toBe(
      indicatorOptionKey("plugin-y", "coverage_percentage"),
    );
  });

  it("indicatorOptions menghasilkan dua pilihan terpisah", () => {
    expect(indicatorOptions(rows).map((option) => option.pluginId)).toEqual([
      "plugin-x",
      "plugin-y",
    ]);
  });

  it("nilainya tidak tercampur saat dibandingkan", () => {
    const plots = [makePlot("a")];
    const fromX = comparisonEntries(plots, rows, {
      pluginId: "plugin-x",
      indicator: "coverage_percentage",
    });
    expect(fromX.map((entry) => entry.value)).toEqual([40]);
  });
});

describe("withMember (immutability)", () => {
  const original: ReadonlySet<string> = new Set(["a", "b"]);

  it("menambah anggota tanpa mengubah Set asli", () => {
    const added = withMember(original, "c", true);
    expect([...added]).toEqual(["a", "b", "c"]);
    expect([...original]).toEqual(["a", "b"]);
    expect(added).not.toBe(original);
  });

  it("menghapus anggota tanpa mengubah Set asli", () => {
    const removed = withMember(original, "a", false);
    expect([...removed]).toEqual(["b"]);
    expect([...original]).toEqual(["a", "b"]);
  });
});

describe("Ringkasan plot: visibleSummaryRows, isCountIndicator, summaryValue", () => {
  const rows = [
    makeRow("a", "veg-cov", "coverage_percentage", 86.337709, "%"),
    makeRow("a", "veg-cov", "plots_analyzed", 0, "items"),
    makeRow("a", "veg-cov", "grid_cells", 16, "items"),
  ];

  it("plots_analyzed disembunyikan, array asli tidak berubah", () => {
    expect(visibleSummaryRows(rows).map((row) => row.indicator)).toEqual([
      "coverage_percentage",
      "grid_cells",
    ]);
    expect(rows).toHaveLength(3);
  });

  it("isCountIndicator mengenali count, cells, pixels, dan satuan items", () => {
    expect(isCountIndicator({ indicator: "tree_count", unit: null })).toBe(true);
    expect(isCountIndicator({ indicator: "grid_cells", unit: "items" })).toBe(true);
    expect(isCountIndicator({ indicator: "total_pixels", unit: "px" })).toBe(true);
    expect(isCountIndicator({ indicator: "coverage_percentage", unit: "%" })).toBe(false);
  });

  // Fungsi cadangan untuk memastikan nilai non-hitungan diteruskan apa adanya.
  const format = summaryValue(() => "cadangan");

  it("hitungan tampil bulat; satuan px tetap, items dihilangkan", () => {
    expect(format(makeRow("a", "veg-cov", "grid_cells", 16, "items"))).toBe("16");
    expect(format(makeRow("a", "veg-cov", "total_pixels", 55225, "px"))).toBe("55225 px");
  });

  it("persentase dan teks memakai formatter cadangan", () => {
    expect(format(makeRow("a", "veg-cov", "coverage_percentage", 86.3, "%"))).toBe("cadangan");
    expect(format(makeRow("a", "veg-cov", "classification", null))).toBe("cadangan");
  });
});
