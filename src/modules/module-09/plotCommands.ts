import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "@tauri-apps/api/core";

import type { AoiFeature } from "../module-03/types/aoi";
import { errorMessage } from "./plotAnalytics";

/** A stored plot boundary with its geodesic metrics. */
export interface PlotRecord {
  id: string;
  projectId: string | null;
  sessionId: string | null;
  name: string;
  geometry: { type: "Polygon"; coordinates: number[][][] };
  sourceAoiId: string | null;
  areaM2: number;
  areaHa: number;
  perimeterM: number;
  createdAt: string;
  updatedAt: string;
}

interface PlotImportOutcome {
  plots: PlotRecord[];
  skipped: string[];
}

const PROJECT_KEY = "m1_last_project_id";

/** Project id from the stored value: a bare id string, or an object with `id`. Pure. */
const projectIdFrom = (parsed: unknown): string | null =>
  [
    parsed,
    parsed !== null && typeof parsed === "object" && "id" in parsed
      ? (parsed as { id?: unknown }).id
      : null,
  ].find((candidate): candidate is string => typeof candidate === "string" && candidate !== "") ??
  null;

/** Project currently selected in Module 1, if the app recorded one. */
export function currentProjectId(): string | null {
  try {
    return projectIdFrom(JSON.parse(window.localStorage.getItem(PROJECT_KEY) || "null"));
  } catch {
    return null;
  }
}

export function listPlots(projectId: string | null): Promise<PlotRecord[]> {
  return isTauri() ? invoke<PlotRecord[]>("list_plots", { projectId }) : Promise.resolve([]);
}

/** GeoJSON Polygon geometry accepted by `create_plot`. */
interface PlotGeometry {
  type: "Polygon";
  coordinates: number[][][];
}

function createPlot(
  name: string,
  geometry: PlotGeometry,
  projectId: string | null,
  sessionId: string | null = null,
  sourceAoiId: string | null = null,
): Promise<PlotRecord> {
  return invoke<PlotRecord>("create_plot", {
    name,
    geometry,
    projectId,
    sessionId,
    sourceAoiId,
  });
}

/**
 * Creates one plot per AOI, one after another (FR-9.1.1). A failing AOI does
 * not stop the others; resolves to the failure messages.
 */
export function createPlotsFromAois(aois: readonly AoiFeature[]): Promise<string[]> {
  return aois.reduce<Promise<string[]>>(
    (previous, aoi) =>
      previous.then((failures) =>
        createPlot(
          aoi.properties.name,
          aoi.geometry,
          currentProjectId(),
          null,
          aoi.properties.aoi_id,
        )
          .then(() => failures)
          .catch((err) => [...failures, `${aoi.properties.name}: ${errorMessage(err)}`]),
      ),
    Promise.resolve([]),
  );
}

export function renamePlot(plotId: string, name: string): Promise<PlotRecord> {
  return invoke<PlotRecord>("rename_plot", { plotId, name });
}

export function deletePlot(plotId: string): Promise<void> {
  return invoke<void>("delete_plot", { plotId });
}

export function importPlots(path: string, projectId: string | null): Promise<PlotImportOutcome> {
  return invoke<PlotImportOutcome>("import_plots_into_project", { path, projectId });
}

const AREA_FORMATS: ReadonlyArray<{
  applies: (areaHa: number) => boolean;
  format: (areaM2: number, areaHa: number) => string;
}> = [
  { applies: (areaHa) => areaHa >= 1, format: (_, areaHa) => `${areaHa.toFixed(2)} ha` },
  {
    applies: (areaHa) => areaHa >= 0.01,
    format: (_, areaHa) => `${(areaHa * 10_000).toFixed(0)} m²`,
  },
  { applies: () => true, format: (areaM2) => `${areaM2.toFixed(1)} m²` },
];

/** Area formatted for display: m² below a hectare, ha above. */
export function formatArea(areaM2: number, areaHa: number): string {
  return (AREA_FORMATS.find((rule) => rule.applies(areaHa)) ?? AREA_FORMATS[2]).format(
    areaM2,
    areaHa,
  );
}

/** Perimeter formatted for display. */
export function formatPerimeter(perimeterM: number): string {
  return perimeterM >= 1000 ? `${(perimeterM / 1000).toFixed(2)} km` : `${perimeterM.toFixed(0)} m`;
}

/** Stored indicator row (latest value per plot/plugin/key). */
export interface PlotIndicator {
  plotId: string;
  pluginId: string;
  executionId: string | null;
  indicator: string;
  unit: string | null;
  value: number | null;
  textValue: string | null;
  createdAt: string;
}

export function savePlotIndicators(
  plotId: string,
  pluginId: string,
  executionId: string | null,
  metrics: Record<string, unknown>,
): Promise<number> {
  return invoke<number>("save_plot_indicators", { plotId, pluginId, executionId, metrics });
}

export function listPlotIndicators(
  plotId: string | null,
  projectId: string | null,
): Promise<PlotIndicator[]> {
  return isTauri()
    ? invoke<PlotIndicator[]>("list_plot_indicators", { plotId, projectId })
    : Promise.resolve([]);
}

/** Number with 0 digits from 100 up, 2 below, plus the unit. */
const formatIndicatorNumber = (value: number, unit: string | null): string =>
  `${value.toFixed(Math.abs(value) >= 100 ? 0 : 2)}${unit ? ` ${unit}` : ""}`;

/** Human-readable indicator value. */
export function formatIndicator(indicator: PlotIndicator): string {
  return indicator.value !== null
    ? formatIndicatorNumber(indicator.value, indicator.unit)
    : (indicator.textValue ?? "");
}

/**
 * Keeps the project's plot layer in Map Explorer in step with its plots:
 * republished when it exists (or when `createIfMissing`), removed once no plot
 * is left. Resolves to the published layer, or null when nothing was published.
 */
export function syncPlotsLayer(
  projectId: string | null,
  createIfMissing: boolean,
): Promise<{ layer_name: string } | null> {
  return isTauri()
    ? invoke<{ layer_name: string } | null>("sync_plots_layer", { projectId, createIfMissing })
    : Promise.resolve(null);
}

interface AnalysePlotsOrthoPayload {
  orthoId: string;
  plotIds: string[];
  pluginId: string;
  parameters?: Record<string, unknown>;
}

interface PlotAnalysisOutcome {
  successfulPlots: number;
  failedPlots: string[];
  totalSlicesProcessed: number;
}

export interface PlotAnalysisProgressEvent {
  stage: string;
  plotIndex: number;
  totalPlots: number;
  plotName: string;
  sliceIndex: number;
  totalSlices: number;
  percent: number;
  message: string;
}

/** Runs a plugin over plots using a georeferenced orthomosaic raster with tiled slicing. */
export function analysePlotsFromOrtho(
  payload: AnalysePlotsOrthoPayload,
): Promise<PlotAnalysisOutcome> {
  return invoke<PlotAnalysisOutcome>("analyse_plots_from_ortho", { payload });
}

/** How a plot's flight photo was chosen (`MatchMethod` in `photo_matching.rs`). */
export type PhotoMatchMethod = "overlap" | "nearest";

/** The flight photo chosen for one plot. */
export interface MatchedPhoto {
  imageId: string;
  fileName: string;
  /** Share of the plot's area inside the photo footprint, 0–100. */
  coveragePct: number;
  /** Ground gap between the plot and the footprint, 0 when they overlap. */
  distanceM: number;
  method: PhotoMatchMethod;
}

/** One plot and its photo; `photo` is null when the session has no photo with a footprint. */
export interface PlotPhotoMatch {
  plotId: string;
  photo: MatchedPhoto | null;
}

/**
 * Matches each plot to its own photo in a flight session: the photo whose
 * footprint covers most of the plot, otherwise the nearest footprint.
 */
export function matchPlotPhotos(plotIds: string[], sessionId: string): Promise<PlotPhotoMatch[]> {
  return isTauri()
    ? invoke<PlotPhotoMatch[]>("match_plot_photos", { plotIds, sessionId })
    : Promise.resolve(plotIds.map((plotId) => ({ plotId, photo: null })));
}

/** A producer run made during a plot run, as its job result reported it. */
export interface ProducedRun {
  pluginId: string;
  artifacts: Record<string, unknown>;
}

/** One resolved mask input of a consumer plugin. */
interface ChainInput {
  producerId: string;
  artifact: string;
  filePath: string;
  origin: "stored" | "fresh";
}

/** Next mask-chaining step for one photo (`MaskChainStep` in `mask_chain.rs`). */
export type MaskChainStep =
  | { kind: "ready"; parameters: Record<string, unknown>; inputs: ChainInput[] }
  | { kind: "runProducer"; producerId: string; artifact: string }
  | { kind: "blocked"; reason: string };

/**
 * Before running `pluginId` on a flight photo: the parameters that point it at
 * a vegetation mask (stored, or made earlier in this run and listed in
 * `produced`), or the producer plugin to run on the photo first.
 */
export function resolvePlotMaskChain(
  pluginId: string,
  imageId: string,
  produced: readonly ProducedRun[],
): Promise<MaskChainStep> {
  return invoke<MaskChainStep>("resolve_plot_mask_chain", { pluginId, imageId, produced });
}
