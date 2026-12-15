export interface ImageObservation {
  imageId: string;
  filePath: string;
  capturedAt: string;
  latitude: number | null;
  longitude: number | null;
  altitudeM: number | null;
  /** Module 1's ground sample distance (m/px), when stored. */
  gsdM?: number | null;
  /** North-up footprint `[min_lon, min_lat, max_lon, max_lat]` from the backend. */
  footprintBounds?: readonly [number, number, number, number] | null;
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
  unit?: string;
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

export interface TreeDensityComparison {
  beforeAreaM2: number;
  afterAreaM2: number;
  areaDiffers: boolean;
  beforeDensity: number;
  afterDensity: number;
  densityDelta: number;
  unit: string;
}

export interface TypedMetricDelta {
  metric: string;
  unit: string;
  before: number;
  after: number;
  delta: number;
  direction: string;
}

export interface Module11TemporalPayload {
  integrationStatus: string;
  vegetationCoverage: TypedMetricDelta;
  treeCount: TypedMetricDelta | null;
  treeDensity: TreeDensityComparison | null;
  landCoverTransitions: Record<string, number>;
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
  treeCountUnavailableReason: string | null;
  treeCountChanges: TreeCountChange[];
  treeCountSummary: TreeCountSummary;
  treeDensityComparison: TreeDensityComparison | null;
  locationMagnitudes: SignificantChangeArea[];
  magnitudeSummary: MagnitudeSummary;
  unmatchedLocations: string[];
  skippedImages: SkippedImage[];
  visualization: ChangeVisualization;
  temporalChangeResult: TemporalChangeContractDto;
  module11Payload: Module11TemporalPayload;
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

export interface MultiPeriodSnapshot {
  sessionId: string;
  sessionName: string;
  observation: ImageObservation;
  date: string;
  coveragePercent: number;
  coverageSource: string;
}

export interface MultiPeriodReport {
  projectId: string;
  periods: MultiPeriodSnapshot[];
  steps: TimelineStepSummary[];
  totalIntervalDays: number;
  netChangePercent: number;
  significanceThreshold: number;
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

export interface TemporalPluginItemStatus {
  pluginId: string;
  name: string;
  role: string;
  installed: boolean;
  enabled: boolean;
  binaryPresent: boolean;
  healthStatus: string;
  missingAssets: string[];
  ready: boolean;
  cachedBefore: boolean;
  cachedAfter: boolean;
  reason: string | null;
}

export interface TemporalPluginStatusReport {
  plugins: TemporalPluginItemStatus[];
  beforeImageId: string | null;
  afterImageId: string | null;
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
