/**
 * TypeScript domain models for Module 7 (Tree Detection & Counting).
 * Mirrors `src-tauri/src/modules/module_07/models.rs`.
 */

export type DensityUnit = "per_ha" | "per_m2";
export type TreeExportFormat = "geojson" | "json" | "csv";

export interface TreeBBox {
  readonly x_min: number;
  readonly y_min: number;
  readonly x_max: number;
  readonly y_max: number;
}

export interface TreeGeoCoordinate {
  readonly latitude: number;
  readonly longitude: number;
}

export interface TreeDetectionItem {
  readonly detection_id: string;
  readonly bbox: TreeBBox;
  readonly confidence: number;
  readonly center: TreeGeoCoordinate;
  readonly area_m2: number;
}

export interface ExecutionTimings {
  readonly preprocess_time_ms: number;
  readonly model_load_time_ms: number;
  readonly inference_time_ms: number;
  readonly postprocess_time_ms: number;
  readonly total_time_ms: number;
}

export interface GeoreferenceSnapshot {
  readonly center: TreeGeoCoordinate;
  readonly gsd_m: number;
  readonly width_px: number;
  readonly height_px: number;
  readonly rotation_deg: number;
}

export interface TreeDetectionStatistics {
  readonly total_trees: number;
  readonly avg_confidence: number;
  readonly counted_at: string;
  readonly density_value: number;
  readonly density_unit: string;
  readonly area_m2: number;
  readonly removed_low_confidence: number;
  readonly threshold_used: number;
  readonly plot_id: string | null;
  readonly trees_outside_area: number;
}

export interface TreeDetectionMetadata {
  readonly plugin_version: string;
  readonly model_name: string;
  readonly model_version: string | null;
  readonly executed_at: string;
  readonly device: string;
  readonly device_name: string;
  readonly cuda_available: boolean;
  readonly mixed_precision: boolean;
  readonly cache_hit: boolean;
  readonly cache_dir: string | null;
  readonly fallback_reason: string | null;
  readonly image_id: string;
  readonly project_id: string;
  readonly processing_time_s: number;
  readonly timings: ExecutionTimings;
  readonly georeference: GeoreferenceSnapshot | null;
  readonly source_image_path: string | null;
  readonly warnings: readonly string[];
}

export interface TreeDetectionRunSummary {
  readonly id: string;
  readonly imageId: string;
  readonly imageFilename: string;
  readonly imagePath: string;
  readonly sessionId: string | null;
  readonly sessionName: string | null;
  readonly executionId: string;
  readonly treeCount: number;
  readonly treeDensity: number;
  readonly treeDensityUnit: string;
  readonly analysisAreaM2: number;
  readonly avgConfidence: number;
  readonly confidenceThreshold: number;
  readonly modelName: string;
  readonly executionStatus: string;
  readonly executionDevice: string;
  readonly deviceName: string;
  readonly mixedPrecision: boolean;
  readonly modelCacheHit: boolean;
  readonly totalTimeMs: number;
  readonly preprocessTimeMs: number;
  readonly modelLoadTimeMs: number;
  readonly inferenceTimeMs: number;
  readonly postprocessTimeMs: number;
  readonly createdAt: string;
  readonly hasReview: boolean;
  readonly pluginOutputPath: string | null;
  readonly treePointsPath: string | null;
  readonly overlayPath: string | null;
  readonly bounds: [number, number, number, number] | null;
}

export interface SavedTreeReviewRecord {
  readonly reviewerId: string;
  readonly reviewedAt: string;
  readonly note: string | null;
  readonly removedIds: readonly string[];
  readonly editedIds: readonly string[];
  readonly addedIds: readonly string[];
}

export interface TreeDetectionRunDetail {
  readonly summary: TreeDetectionRunSummary;
  readonly detections: readonly TreeDetectionItem[];
  readonly statistics: TreeDetectionStatistics;
  readonly metadata: TreeDetectionMetadata;
  readonly bounds: [number, number, number, number] | null;
  readonly overlayDataUrl: string | null;
  readonly review: SavedTreeReviewRecord | null;
}

export interface TreeEditPatch {
  readonly detectionId: string;
  readonly confidence: number;
  readonly latitude: number;
  readonly longitude: number;
  readonly areaM2: number;
}

export interface ManualTreeAddition {
  readonly detectionId?: string;
  readonly latitude: number;
  readonly longitude: number;
  readonly confidence: number;
  readonly areaM2?: number;
}

export interface SaveTreeReviewRequest {
  readonly imageId: string;
  readonly sessionId?: string | null;
  readonly executionId: string;
  readonly pluginOutputPath: string;
  readonly treePointsPath?: string | null;
  readonly overlayPath?: string | null;
  readonly bounds?: [number, number, number, number] | null;
  readonly densityUnit?: DensityUnit;
  readonly removeDetectionIds: readonly string[];
  readonly editedDetections: readonly TreeEditPatch[];
  readonly manualAdditions: readonly ManualTreeAddition[];
  readonly reviewerId: string;
  readonly note?: string | null;
}

export interface SaveTreeReviewResult {
  readonly detail: TreeDetectionRunDetail;
  readonly removedCount: number;
  readonly editedCount: number;
  readonly addedCount: number;
  readonly overlayUpdated: boolean;
  readonly mapLayerSynced: boolean;
}

export interface TreeDetectionHardwareStatus {
  readonly pluginId: string;
  readonly pluginVersion: string;
  readonly pluginEnabled: boolean;
  readonly pluginHealthy: boolean;
  readonly selectedDevice: string;
  readonly cudaAvailable: boolean;
  readonly deviceName: string;
  readonly vramMb: number | null;
  readonly fp16Supported: boolean;
  readonly torchVersion: string | null;
  readonly gpuPolicySupport: string;
  readonly gpuPolicyDriver: string | null;
  readonly fallbackReason: string | null;
  readonly modelCacheStatus: string;
  readonly modelCacheDir: string | null;
  readonly modelCacheSizeMb: number | null;
  readonly modelCacheSha256Prefix: string | null;
  readonly modelCacheError: string | null;
  readonly error: string | null;
}

export interface TreeExportResult {
  readonly filePath: string | null;
  readonly format: TreeExportFormat;
  readonly recordCount: number;
  readonly previewText: string | null;
}

/** Local editable detection state inside the Module 7 review workbench. */
export interface EditableTreeDetection {
  readonly detectionId: string;
  readonly confidence: number;
  readonly latitude: number;
  readonly longitude: number;
  readonly areaM2: number;
  readonly bbox: TreeBBox;
  readonly origin: "model" | "manual";
  readonly status: "original" | "edited" | "added" | "removed";
}

export interface ReviewDraftState {
  readonly items: readonly EditableTreeDetection[];
  readonly densityUnit: DensityUnit;
  readonly reviewerId: string;
  readonly note: string;
  readonly manualSequence: number;
}

export interface DensityGridCell {
  readonly id: string;
  readonly bounds: [[number, number], [number, number]];
  readonly count: number;
  readonly areaM2: number;
  readonly densityPerHa: number;
  readonly intensity: number;
}
