/**
 * Unit test fungsi murni Modul 9 (REQUIREMENTS.md bagian 7.2: UT-1 s.d. UT-3).
 * Jalankan: `npm run test:unit`.
 */
import { describe, expect, it } from "vitest";

import {
  comparisonEntries,
  defaultDirection,
  errorSummary,
  indicatorOptionKey,
  indicatorOptions,
  indicatorStats,
  isCountIndicator,
  LOWER_IS_BETTER,
  photoBounds,
  plotInPhotoFrame,
  plotTouchesBounds,
  rankEntries,
  runIssueKind,
  summaryValue,
  visibleSummaryRows,
  withMember,
  type ComparisonEntry,
  type LonLatBounds,
} from "./plotAnalytics";
import type { StoredImage } from "../module-01/sessionCommands";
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

// Pure function (Week 1): plot contoh dengan satu ring [lon, lat].
const ringPlot = (ring: number[][]): PlotRecord => ({
  ...makePlot("r"),
  geometry: { type: "Polygon", coordinates: [ring] },
});

// Pure function (Week 1): footprint yang dikirim backend untuk foto di ekuator pada
// ketinggian `altitude`: lebar 2 · alt · tan(30°), tinggi 3/4 lebar (4000 × 3000 px).
const backendFootprint = (altitude: number | null): LonLatBounds | null => {
  if (altitude === null) return null;
  const halfWidth = (altitude * Math.tan(Math.PI / 6)) / 111_320;
  const halfHeight = halfWidth * 0.75;
  return [-halfWidth, -halfHeight, halfWidth, halfHeight];
};

// Pure function (Week 1): foto session contoh; field lain tidak dipakai footprint.
const makeImage = (altitude: number | null): StoredImage => ({
  footprintBounds: backendFootprint(altitude),
  id: "img",
  sessionId: "s1",
  filePath: "foto.jpg",
  locationLat: 0,
  locationLon: 0,
  capturedAt: null,
  exposureStatus: null,
  blurScore: null,
  isBlurry: null,
  gpsAltitudeM: altitude,
  headingDeg: null,
  width: 4000,
  height: 3000,
  format: "jpeg",
  make: null,
  cameraModel: null,
  fileSize: null,
  rawSiblingId: null,
  analysisReady: true,
});

describe("Footprint foto session (ISU-9.4, saran Modul 5)", () => {
  it("photoBounds berurutan [min_lon, min_lat, max_lon, max_lat] di sekitar titik GPS", () => {
    const bounds = photoBounds(makeImage(100));
    expect(bounds).not.toBeNull();
    const [west, south, east, north] = bounds as LonLatBounds;
    expect(west).toBeLessThan(0);
    expect(east).toBeGreaterThan(0);
    expect(south).toBeLessThan(0);
    expect(north).toBeGreaterThan(0);
    // Lebar = 2 · 100 m · tan(30°) ≈ 115,47 m; 1° bujur di ekuator = 111.320 m.
    expect((east - west) * 111_320).toBeCloseTo(115.47, 1);
  });

  it("photoBounds null bila ketinggian tidak ada", () => {
    expect(photoBounds(makeImage(null))).toBeNull();
  });

  const photo: LonLatBounds = [0, 0, 1, 1];

  it("plot di dalam foto, menutupi foto, atau melintang menyentuh foto", () => {
    const inside = ringPlot([
      [0.2, 0.2],
      [0.4, 0.2],
      [0.4, 0.4],
      [0.2, 0.2],
    ]);
    const covering = ringPlot([
      [-1, -1],
      [2, -1],
      [2, 2],
      [-1, 2],
      [-1, -1],
    ]);
    const crossing = ringPlot([
      [-1, 0.4],
      [2, 0.4],
      [2, 0.6],
      [-1, 0.6],
      [-1, 0.4],
    ]);
    expect(plotTouchesBounds(inside, photo)).toBe(true);
    expect(plotTouchesBounds(covering, photo)).toBe(true);
    expect(plotTouchesBounds(crossing, photo)).toBe(true);
  });

  it("plot di luar foto dilewati, termasuk plot L yang kotak batasnya menutupi foto", () => {
    const outside = ringPlot([
      [2, 2],
      [3, 2],
      [3, 3],
      [2, 2],
    ]);
    const lShape = ringPlot([
      [-2, -2],
      [3, -2],
      [3, -1],
      [-1, -1],
      [-1, 3],
      [-2, 3],
      [-2, -2],
    ]);
    expect(plotTouchesBounds(outside, photo)).toBe(false);
    expect(plotTouchesBounds(lShape, photo)).toBe(false);
  });
});

describe("Pesan hasil analisis di dialog", () => {
  it("errorSummary mengambil baris terakhir traceback", () => {
    const stderr = [
      "Plugin process failed with status 1. Stderr: Traceback (most recent call last):",
      '  File "main.py", line 12, in <module>',
      "ModuleNotFoundError: No module named 'numpy'",
      "",
    ].join("\n");
    expect(errorSummary(stderr)).toBe("ModuleNotFoundError: No module named 'numpy'");
  });

  it("errorSummary mengembalikan pesan satu baris apa adanya", () => {
    expect(errorSummary("plugin run failed")).toBe("plugin run failed");
    expect(errorSummary("")).toBe("");
  });

  it("runIssueKind membedakan plot yang dilewati dari yang gagal", () => {
    const skipped = "tes3: not covered by this photo (skipped)";
    expect(runIssueKind([skipped])).toBe("skipped");
    expect(runIssueKind([skipped, "tes1: No module named 'numpy'"])).toBe("failed");
  });
});

describe("Plot di frame foto yang berputar", () => {
  // Foto 115 m × 86 m di ekuator; plot kecil 40 m di timur pusat foto (di luar sisi
  // utara-selatan foto saat diputar 90°, tetapi masih di dalam bila tidak berputar).
  const meters = (m: number) => m / 111_320;
  const eastPlot = ringPlot([
    [meters(50), meters(-2)],
    [meters(54), meters(-2)],
    [meters(54), meters(2)],
    [meters(50), meters(2)],
    [meters(50), meters(-2)],
  ]);

  it("plot tidak berubah bila foto tidak punya heading", () => {
    expect(plotInPhotoFrame(eastPlot, makeImage(100))).toBe(eastPlot);
  });

  it("uji sentuh mengikuti foto yang berputar", () => {
    const image = makeImage(100);
    const bounds = photoBounds(image) as LonLatBounds;
    expect(plotTouchesBounds(plotInPhotoFrame(eastPlot, image), bounds)).toBe(true);
    // Diputar 90°, sisi panjang foto (115 m) membujur utara-selatan dan lebarnya ±43 m.
    const turned = { ...image, headingDeg: 90 };
    expect(plotTouchesBounds(plotInPhotoFrame(eastPlot, turned), bounds)).toBe(false);
  });

  it("titik di timur pusat foto berpindah ke atas foto setelah diputar 90°", () => {
    const turned = { ...makeImage(100), headingDeg: 90 };
    const [lon, lat] = plotInPhotoFrame(eastPlot, turned).geometry.coordinates[0][0];
    expect(lon).toBeCloseTo(meters(2), 9);
    expect(lat).toBeCloseTo(meters(50), 9);
  });
});
