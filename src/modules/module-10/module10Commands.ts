import { invoke } from "@tauri-apps/api/core";

/**
 * Typed IPC wrappers around the Rust Temporal Change Analysis commands (`commands::temporal`).
 */

export interface ImageObservation {
  imageId: string;
  filePath: string;
  capturedAt: string;
  latitude: number | null;
  longitude: number | null;
  altitudeM: number | null;
  width: number | null;
  height: number | null;
}

export interface ObservationPeriod {
  date: string;
  observations: ImageObservation[];
}

export type ObservationSkipReason = "missing_capture_time" | "not_analysis_ready";

export interface SkippedImage {
  imageId: string;
  filePath: string;
  reason: ObservationSkipReason;
}

export interface SessionObservationPeriods {
  sessionId: string;
  periods: ObservationPeriod[];
  skipped: SkippedImage[];
}

export interface VegetationCoverage {
  sampledPixels: number;
  vegetationPixels: number;
  coveragePercent: number;
}

export interface VegetationCoverageChange {
  before: number;
  after: number;
  change: number;
}

export type SpatialComparability =
  | { status: "comparable"; distanceM: number }
  | { status: "disjoint"; distanceM: number }
  | { status: "unverified" };

export interface VegetationChangeReport {
  before: ImageObservation;
  after: ImageObservation;
  intervalDays: number;
  spatialComparability: SpatialComparability;
  beforeCoverage: VegetationCoverage;
  afterCoverage: VegetationCoverage;
  change: VegetationCoverageChange;
}

export function getObservationPeriods(sessionId: string) {
  return invoke<SessionObservationPeriods>("get_observation_periods", { sessionId });
}

export function getVegetationChange(sessionId: string) {
  return invoke<VegetationChangeReport>("get_vegetation_change", { sessionId });
}

export interface LandCoverChange {
  locationId: string;
  before: string;
  after: string;
  changed: boolean;
}

export interface LandCoverSummary {
  totalLocations: number;
  changedCount: number;
  unchangedCount: number;
  transitions: Record<string, number>;
}

export type TreeCountDirection = "bertambah" | "berkurang" | "tetap";

export interface TreeCountChange {
  locationId: string;
  before: number;
  after: number;
  change: number;
  direction: TreeCountDirection;
}

export interface TreeCountSummary {
  totalLocations: number;
  totalBefore: number;
  totalAfter: number;
  netChange: number;
  increasedCount: number;
  decreasedCount: number;
  unchangedCount: number;
}

export type MagnitudeLevel = "rendah" | "sedang" | "tinggi";
export type MagnitudeDirection = "meningkat" | "menurun" | "tetap";

export interface ChangeMagnitudeEntry {
  locationId: string;
  before: number;
  after: number;
  change: number;
  magnitude: number;
  direction: MagnitudeDirection;
  level: MagnitudeLevel;
}

export interface MagnitudeSummary {
  totalLocations: number;
  lowCount: number;
  mediumCount: number;
  highCount: number;
  meanMagnitude: number;
  maxMagnitude: number;
}

export type SignificantChangeArea = ChangeMagnitudeEntry & { significant: boolean };

export function getLandCoverChanges(
  beforeClasses: Record<string, string>,
  afterClasses: Record<string, string>,
) {
  return invoke<LandCoverChange[]>("get_land_cover_changes", { beforeClasses, afterClasses });
}

export function getTreeCountChanges(
  beforeCounts: Record<string, number>,
  afterCounts: Record<string, number>,
) {
  return invoke<TreeCountChange[]>("get_tree_count_changes", { beforeCounts, afterCounts });
}

export function getChangeMagnitudes(
  beforeValues: Record<string, number>,
  afterValues: Record<string, number>,
) {
  return invoke<ChangeMagnitudeEntry[]>("get_change_magnitudes", { beforeValues, afterValues });
}

export function getSignificantChangeAreas(
  beforeValues: Record<string, number>,
  afterValues: Record<string, number>,
  threshold?: number,
) {
  return invoke<SignificantChangeArea[]>("get_significant_change_areas", {
    beforeValues,
    afterValues,
    threshold,
  });
}

export interface ChangeVisualization {
  beforeImagePath: string;
  afterImagePath: string;
  landCover: LandCoverChange[];
  treeCount: TreeCountChange[];
  vegetation: VegetationCoverageChange | null;
}

export interface TemporalChangeContractDto {
  vegetation_coverage_change: { before: number; after: number; delta: number };
  land_cover_transition: Record<string, number>;
  tree_count_delta: number;
}

export interface SessionComparisonReport {
  comparisonId: string;
  before: ImageObservation;
  after: ImageObservation;
  intervalDays: number;
  spatialComparability: SpatialComparability;
  beforeCoverage: VegetationCoverage;
  afterCoverage: VegetationCoverage;
  change: VegetationCoverageChange;
  magnitude: number;
  magnitudeLevel: MagnitudeLevel;
  significanceThreshold: number;
  beforeCoverageSource: string;
  afterCoverageSource: string;
  contributingPlugins: string[];
  landCoverAvailable: boolean;
  landCoverChanges: LandCoverChange[];
  landCoverSummary: LandCoverSummary;
  treeCountAvailable: boolean;
  treeCountChanges: TreeCountChange[];
  treeCountSummary: TreeCountSummary;
  locationMagnitudes: SignificantChangeArea[];
  magnitudeSummary: MagnitudeSummary;
  unmatchedLocations: string[];
  skippedImages: SkippedImage[];
  visualization: ChangeVisualization;
  temporalChangeResult: TemporalChangeContractDto;
  summary: {
    landCoverChanges: string[];
    treeCountChanges: string[];
    vegetationChange: string | null;
  };
}

export interface TimelineStepSummary {
  beforeSessionId: string;
  beforeSessionName: string;
  afterSessionId: string;
  afterSessionName: string;
  beforeDate: string;
  afterDate: string;
  intervalDays: number;
  beforeCoveragePercent: number;
  afterCoveragePercent: number;
  delta: number;
  magnitude: number;
  magnitudeLevel: MagnitudeLevel;
  significant: boolean;
  beforeSource: string;
  afterSource: string;
}

export interface ComparisonRecord {
  id: string;
  projectId: string | null;
  beforeSessionId: string;
  afterSessionId: string;
  beforeImageId: string;
  afterImageId: string;
  beforeDate: string;
  afterDate: string;
  intervalDays: number;
  metric: string;
  beforeValue: number;
  afterValue: number;
  delta: number;
  magnitude: number;
  magnitudeLevel: MagnitudeLevel;
  createdAt: string;
}

export function compareSessions(
  beforeSessionId: string,
  afterSessionId: string,
  threshold?: number,
): Promise<SessionComparisonReport> {
  return invoke<SessionComparisonReport>("compare_sessions", {
    beforeSessionId,
    afterSessionId,
    threshold,
  });
}

export function compareProjectTimeline(
  projectId: string,
  threshold?: number,
): Promise<TimelineStepSummary[]> {
  return invoke<TimelineStepSummary[]>("compare_project_timeline", {
    projectId,
    threshold,
  });
}

export function getChangeSummary(projectId: string): Promise<ComparisonRecord[]> {
  return invoke<ComparisonRecord[]>("get_change_summary", { projectId });
}

export function exportComparisonJson(comparisonId: string): Promise<string> {
  return invoke<string>("export_comparison_json", { comparisonId });
}

export interface ChangeFeature {
  changeType: "gain" | "loss";
  pixels: number;
  areaM2: number;
  bbox: [number, number, number, number];
}

export interface GeoJsonFeatureCollection {
  type: "FeatureCollection";
  features: Array<{
    type: "Feature";
    geometry: {
      type: "Polygon";
      coordinates: number[][][];
    };
    properties: {
      change_type: "gain" | "loss";
      pixels: number;
      area_m2: number;
    };
  }>;
}

export interface SpatialChangeReport {
  beforeBounds: [number, number, number, number];
  afterBounds: [number, number, number, number];
  changeBounds: [number, number, number, number];
  gridWidth: number;
  gridHeight: number;
  gainAreaM2: number;
  lossAreaM2: number;
  changedFractionPercent: number;
  magnitude: number;
  magnitudeLevel: MagnitudeLevel;
  features: ChangeFeature[];
  geojson: GeoJsonFeatureCollection;
  layerId: string;
  layerName: string;
  beforeMaskSource: string;
  afterMaskSource: string;
}

export function detectChangeAreas(
  beforeSessionId: string,
  afterSessionId: string,
  minAreaM2 = 10,
): Promise<SpatialChangeReport> {
  return invoke<SpatialChangeReport>("detect_change_areas", {
    beforeSessionId,
    afterSessionId,
    minAreaM2,
  });
}
