/**
 * Module 9 — pure analytics helpers for the Plots tab.
 *
 * Functional core only: no I/O, no React, no mutation of inputs. Every
 * function returns a new value, so it can be checked without the app running.
 * Style rules: NFR-9.1.4–9.1.7 in `REQUIREMENTS.md` (branching via lookup
 * tables, one-level ternaries and `??`; collections via array HOFs).
 */
import type { ParameterDefinition, PluginDetailsDto } from "../../types/plugin";
import type { Project } from "../module-01/projectCommands";
import type { StoredImage } from "../module-01/sessionCommands";
import type { StoredImageMetadata } from "../module-03/types/storage";
import { isTurned, makePhotoFrame, polygonToPhotoFrame } from "../module-03/lib/photoFootprint";
import type { PlotIndicator, PlotRecord } from "./plotCommands";
import { lonLatBounds, type LonLatBounds } from "../../lib/geo";
import { translate } from "../../lib/i18n";
import { localizeError } from "../../lib/i18n/errors";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

const ERROR_READERS: ReadonlyArray<(error: unknown) => string | undefined> = [
  // Backend `CommandError`s ({ code, message }) are translated by code.
  (error) =>
    error !== null && typeof error === "object" && "code" in error && "message" in error
      ? localizeError(error)
      : undefined,
  (error) => (typeof error === "string" ? error : undefined),
  (error) => (error instanceof Error ? error.message : undefined),
  (error) =>
    error !== null && typeof error === "object" && "message" in error
      ? String(error.message)
      : undefined,
];

/** Human-readable message from anything thrown by a Tauri command. */
export const errorMessage = (error: unknown): string =>
  ERROR_READERS.map((read) => read(error)).find((text) => text !== undefined) ??
  translate("plugins.error.unexpected");

// filter + reduce (Week 3): baris terakhir yang berisi teks, mis. akhir traceback Python
// "ModuleNotFoundError: No module named 'numpy'"; teks satu baris kembali apa adanya.
export const errorSummary = (text: string): string =>
  text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .reduce((_, line) => line, text);

/** Suffix of a run message for a plot left out because the photo does not cover it. */
export const SKIPPED_SUFFIX = "(skipped)";

/** Kind of the messages left after a run: only skipped plots, or real failures. */
export type RunIssueKind = "skipped" | "failed";

// HOF every (Week 3/5): "skipped" bila semua pesan hanya plot yang dilewati.
export const runIssueKind = (messages: readonly string[]): RunIssueKind =>
  messages.every((message) => message.endsWith(SKIPPED_SUFFIX)) ? "skipped" : "failed";

// ---------------------------------------------------------------------------
// Immutable set helpers (React state updates)
// ---------------------------------------------------------------------------

const SET_UPDATERS: Record<"add" | "remove", <T>(items: ReadonlySet<T>, item: T) => Set<T>> = {
  add: (items, item) => new Set([...items, item]),
  remove: (items, item) => new Set([...items].filter((entry) => entry !== item)),
};

/** New set with `item` included (`on = true`) or removed (`on = false`). */
export const withMember = <T>(items: ReadonlySet<T>, item: T, on: boolean): Set<T> =>
  SET_UPDATERS[on ? "add" : "remove"](items, item);

/**
 * Select all / Clear: an empty set when every id is already checked,
 * otherwise every id. Pure.
 */
export const toggleAll = <T>(items: ReadonlySet<T>, ids: readonly T[]): Set<T> =>
  new Set(ids.length > 0 && ids.every((id) => items.has(id)) ? [] : ids);

/** New set with `item` flipped. */
export const toggleMember = <T>(items: ReadonlySet<T>, item: T): Set<T> =>
  withMember(items, item, !items.has(item));

// ---------------------------------------------------------------------------
// Indicator options (FR-9.6.3)
// ---------------------------------------------------------------------------

/** One selectable indicator: the same name from two plugins is two options. */
interface IndicatorOption {
  key: string;
  pluginId: string;
  indicator: string;
  label: string;
}

/** Stable option key for a (plugin, indicator) pair. */
export const indicatorOptionKey = (pluginId: string, indicator: string): string =>
  `${pluginId}::${indicator}`;

/** Indicator name for display (`coverage_percentage` → `coverage percentage`). */
export const humanizeIndicator = (indicator: string): string => indicator.replace(/_/g, " ");

/**
 * Numeric indicators that can be compared, one option per (plugin, indicator),
 * sorted by indicator name then plugin.
 */
export const indicatorOptions = (indicators: readonly PlotIndicator[]): IndicatorOption[] =>
  Array.from(
    new Map(
      indicators
        .filter((row) => row.value !== null)
        .map((row): [string, IndicatorOption] => [
          indicatorOptionKey(row.pluginId, row.indicator),
          {
            key: indicatorOptionKey(row.pluginId, row.indicator),
            pluginId: row.pluginId,
            indicator: row.indicator,
            label: `${humanizeIndicator(row.indicator)} · ${row.pluginId}`,
          },
        ]),
    ).values(),
  ).sort((a, b) => a.indicator.localeCompare(b.indicator) || a.pluginId.localeCompare(b.pluginId));

// ---------------------------------------------------------------------------
// Comparison and ranking (FR-9.5, FR-9.6)
// ---------------------------------------------------------------------------

/** One plot's value for the compared indicator. */
export interface ComparisonEntry {
  plot: PlotRecord;
  value: number;
  unit: string | null;
}

/**
 * Values of one (plugin, indicator) for every plot that has it. Plots without
 * a value are left out — never treated as 0 (FR-9.5.2).
 */
export const comparisonEntries = (
  plots: readonly PlotRecord[],
  indicators: readonly PlotIndicator[],
  option: Pick<IndicatorOption, "pluginId" | "indicator"> | null,
): ComparisonEntry[] =>
  plots.flatMap((plot) =>
    indicators
      .filter(
        (row) =>
          row.plotId === plot.id &&
          row.pluginId === option?.pluginId &&
          row.indicator === option?.indicator &&
          row.value !== null,
      )
      .slice(0, 1)
      .map((row) => ({ plot, value: row.value as number, unit: row.unit })),
  );

export type SortDirection = "desc" | "asc";

/** Indicators where a smaller value is better; ranked lowest first by default. */
export const LOWER_IS_BETTER: ReadonlySet<string> = new Set([
  "yellowing_pct",
  "browning_pct",
  "moderate_stress_pct",
  "severe_stress_pct",
]);

/** Default ranking direction for an indicator (FR-9.6.2). */
export const defaultDirection = (indicator: string): SortDirection =>
  LOWER_IS_BETTER.has(indicator) ? "asc" : "desc";

const COMPARATORS: Record<SortDirection, (a: ComparisonEntry, b: ComparisonEntry) => number> = {
  desc: (a, b) => b.value - a.value,
  asc: (a, b) => a.value - b.value,
};

/** Ranked copy of `entries`; equal values keep their input order (stable sort). */
export const rankEntries =
  (direction: SortDirection) =>
  (entries: readonly ComparisonEntry[]): ComparisonEntry[] =>
    [...entries].sort(COMPARATORS[direction]);

// ---------------------------------------------------------------------------
// Statistics (FR-9.4.2)
// ---------------------------------------------------------------------------

/** Summary statistics of one indicator across plots. */
interface IndicatorStats {
  count: number;
  mean: number;
  min: number;
  max: number;
  /** Population standard deviation (0 for a single value). */
  stdDev: number;
}

/** Stats over the finite numbers in `values`; `null` entries are ignored. `null` when none. */
export const indicatorStats = (values: readonly (number | null)[]): IndicatorStats | null => {
  const numbers = values.filter(
    (value): value is number => value !== null && Number.isFinite(value),
  );
  const count = numbers.length;
  const mean = numbers.reduce((sum, value) => sum + value, 0) / Math.max(count, 1);
  const variance =
    numbers.reduce((sum, value) => sum + (value - mean) ** 2, 0) / Math.max(count, 1);
  return count === 0
    ? null
    : {
        count,
        mean,
        min: Math.min(...numbers),
        max: Math.max(...numbers),
        stdDev: Math.sqrt(variance),
      };
};

// ---------------------------------------------------------------------------
// Summary (FR-9.7)
// ---------------------------------------------------------------------------

/** One plugin's latest indicators for a plot. */
interface PluginIndicatorGroup {
  pluginId: string;
  rows: PlotIndicator[];
}

/** Latest indicators of one plot, grouped per plugin (first-seen order). */
export const indicatorsByPlugin = (
  indicators: readonly PlotIndicator[],
  plotId: string,
): PluginIndicatorGroup[] => {
  const own = indicators.filter((row) => row.plotId === plotId);
  return Array.from(new Set(own.map((row) => row.pluginId))).map((pluginId) => ({
    pluginId,
    rows: own.filter((row) => row.pluginId === pluginId),
  }));
};

// Immutability (Week 1): metrik plugin yang tidak bermakna di ringkasan satu plot.
const HIDDEN_SUMMARY_INDICATORS: ReadonlySet<string> = new Set(["plots_analyzed"]);

// HOF filter (Week 3/5): buang metrik tersembunyi, array asli tidak diubah.
export const visibleSummaryRows = (rows: readonly PlotIndicator[]): PlotIndicator[] =>
  rows.filter((row) => !HIDDEN_SUMMARY_INDICATORS.has(row.indicator));

// Penanda metrik hitungan, dicari di nama indikator atau satuannya.
const COUNT_MARKERS: readonly string[] = ["count", "cells", "pixels", "items"];

// Closure + HOF some (Week 5): true bila nama atau satuan memuat penanda hitungan.
export const isCountIndicator = (row: Pick<PlotIndicator, "indicator" | "unit">): boolean =>
  COUNT_MARKERS.some((marker) => row.indicator.includes(marker) || row.unit === marker);

// Tabel pemetaan (Record) pengganti percabangan: hanya satuan "px" yang tetap ditampilkan.
const COUNT_UNIT_LABELS: Readonly<Record<string, string>> = { px: " px" };

// Pure function (Week 1): bilangan bulat untuk hitungan, mis. "16" bukan "16.00 items".
const formatCount = (value: number, unit: string | null): string =>
  `${Math.round(value)}${COUNT_UNIT_LABELS[unit ?? ""] ?? ""}`;

// HOF + partial application (Week 3/6): terima formatter cadangan, kembalikan formatter ringkasan.
export const summaryValue =
  (fallback: (row: PlotIndicator) => string) =>
  (row: PlotIndicator): string =>
    row.value !== null && isCountIndicator(row) ? formatCount(row.value, row.unit) : fallback(row);

// ---------------------------------------------------------------------------
// Flight-session footprint (ISU-9.4, saran Modul 5)
// ---------------------------------------------------------------------------

/** `[min_lon, min_lat, max_lon, max_lat]`, the `image_bounds` order plugins M4–M8 read. */
export type { LonLatBounds };

type Point = readonly [number, number];
type Segment = readonly [Point, Point];

// Pure function (Week 1): footprint foto tanpa rotasi (kotak menghadap utara) yang dihitung
// sekali oleh backend (`aap_geo::photo_bounds`), yaitu `image_bounds` yang dibaca plugin; null
// bila GPS atau skala tidak ada. Foto yang berputar sesuai heading ditangani lewat
// `plotInPhotoFrame`.
export const photoBounds = (image: StoredImage): LonLatBounds | null =>
  lonLatBounds(image.footprintBounds);

// Pure function (Week 1): nama berkas foto dari path library (pemisah `/` atau `\`).
export const photoFileName = (image: Pick<StoredImage, "filePath">): string =>
  image.filePath.split(/[/\\]/).pop() ?? image.filePath;

// Pure function (Week 1): plot dipindahkan ke frame foto (diputar balik sebesar heading kamera
// di sekitar pusat foto). Di frame itu foto adalah kotak `photoBounds`, jadi uji sentuh dan
// potongan plugin memakai posisi plot yang benar di atas foto. Plot tidak berubah bila foto
// tidak berputar.
export const plotInPhotoFrame = (plot: PlotRecord, image: StoredImage): PlotRecord => {
  const frame = makePhotoFrame(image.locationLon, image.locationLat, image.headingDeg);
  return isTurned(frame)
    ? {
        ...plot,
        geometry: {
          ...plot.geometry,
          coordinates: polygonToPhotoFrame(plot.geometry.coordinates, frame),
        },
      }
    : plot;
};

// map (Week 3): pasangan titik berurutan; titik terakhir tersambung ke titik pertama.
const ringEdges = (ring: readonly Point[]): Segment[] =>
  ring.map((point, index): Segment => [point, ring[(index + 1) % ring.length]]);

// Pure function (Week 1): empat sudut kotak footprint, searah jarum jam.
const boundsCorners = ([west, south, east, north]: LonLatBounds): Point[] => [
  [west, south],
  [west, north],
  [east, north],
  [east, south],
];

// Closure (Week 5): fungsi penguji yang mengingat kotak footprint.
const insideBounds =
  ([west, south, east, north]: LonLatBounds) =>
  ([lon, lat]: Point): boolean =>
    lon >= west && lon <= east && lat >= south && lat <= north;

// reduce (Week 3): ray casting, setiap sisi yang dilintasi sinar membalik status di dalam/luar.
const insideRing =
  (ring: readonly Point[]) =>
  ([lon, lat]: Point): boolean =>
    ringEdges(ring).reduce(
      (inside, [[x1, y1], [x2, y2]]) =>
        y1 > lat !== y2 > lat && lon < ((x2 - x1) * (lat - y1)) / (y2 - y1) + x1 ? !inside : inside,
      false,
    );

// Pure function (Week 1): arah belok tiga titik (positif, negatif, atau 0 bila segaris).
const turn = ([ax, ay]: Point, [bx, by]: Point, [cx, cy]: Point): number =>
  (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);

// Pure function (Week 1): true bila dua ruas garis saling memotong.
const segmentsCross = ([a, b]: Segment, [c, d]: Segment): boolean =>
  turn(a, b, c) * turn(a, b, d) < 0 && turn(c, d, a) * turn(c, d, b) < 0;

// HOF some (Week 3/5): plot menyentuh foto bila ada titik plot di dalam foto, sudut foto
// di dalam plot, atau sisi keduanya saling memotong.
export const plotTouchesBounds = (plot: PlotRecord, bounds: LonLatBounds): boolean => {
  const ring: Point[] = (plot.geometry.coordinates[0] ?? []).map(([lon, lat]): Point => [lon, lat]);
  return (
    ring.some(insideBounds(bounds)) ||
    boundsCorners(bounds).some(insideRing(ring)) ||
    ringEdges(ring).some((edge) =>
      ringEdges(boundsCorners(bounds)).some((side) => segmentsCross(edge, side)),
    )
  );
};

/**
 * Project the Analyse dialog works in (Issue #276): the Map Explorer's
 * active project when it is in the list, otherwise the first project.
 */
export const initialProjectId = (
  activeProjectId: string | null | undefined,
  projects: readonly Pick<Project, "id">[],
): string =>
  projects.find((project) => project.id === activeProjectId)?.id ?? projects[0]?.id ?? "";

/** An orthomosaic the backend can clip per plot: stored, georeferenced and readable. */
export const usableOrthos = <T extends Pick<StoredImageMetadata, "id" | "bounds" | "is_corrupted">>(
  orthos: readonly T[] | null | undefined,
): T[] =>
  (orthos ?? []).filter((ortho) => Boolean(ortho.id && ortho.bounds && !ortho.is_corrupted));

/**
 * The orthomosaic kept selected after the list changes (e.g. another project
 * was chosen): the previous one when still listed, otherwise the first.
 */
export const keptOrthoId = (
  previous: string,
  orthos: readonly Pick<StoredImageMetadata, "id">[],
): string => (orthos.some((ortho) => ortho.id === previous) ? previous : (orthos[0]?.id ?? ""));

/** The parameter list of a plugin's schema, bare or under `parameters`. */
const parameterList = (raw: PluginDetailsDto["parameters"]): ParameterDefinition[] =>
  ([raw, (raw as { parameters?: unknown } | null)?.parameters].find(Array.isArray) ??
    []) as ParameterDefinition[];

const isSet = (value: unknown): boolean => value !== undefined && value !== null;

/**
 * A numeric default held inside its own schema range: a default below `min`
 * (e.g. `grid_size` with `default: 0`, `min: 1`) becomes `min`, one above
 * `max` becomes `max`. Other defaults are returned unchanged. Pure.
 */
export const clampedDefault = (
  definition: Pick<ParameterDefinition, "default" | "min" | "max">,
): unknown =>
  typeof definition.default === "number"
    ? Math.min(
        Math.max(definition.default, definition.min ?? -Infinity),
        definition.max ?? Infinity,
      )
    : definition.default;

/**
 * A plugin's default parameters: each schema `default` (numbers clamped into
 * their `min`/`max`, see `clampedDefault`), overridden by the values the user
 * saved in the Plugin Manager. Empty values are left out so
 * the plugin applies its own default.
 */
export const parameterDefaults = (
  details: Pick<PluginDetailsDto, "parameters" | "custom_parameters">,
): Record<string, unknown> =>
  Object.fromEntries(
    [
      ...parameterList(details.parameters)
        .filter((definition) => typeof definition?.name === "string")
        .map((definition): [string, unknown] => [definition.name, clampedDefault(definition)]),
      ...Object.entries(details.custom_parameters ?? {}),
    ].filter(([, value]) => isSet(value)),
  );

/** A job's parameters: the plugin's defaults, with the values this run sets on top. */
export const jobParameters = (
  defaults: Readonly<Record<string, unknown>>,
  explicit: Readonly<Record<string, unknown>>,
): Record<string, unknown> => ({ ...defaults, ...explicit });
