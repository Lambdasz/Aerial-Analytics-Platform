/**
 * Typed wrappers around Tauri IPC commands for AOI & spatial measurement.
 *
 * All calls go through {@link invokeMap} (from `error.ts`) so error logging
 * and structured error handling are centralised.
 *
 * @module
 */

import { lonLatBounds } from "../../../lib/geo";
import { invokeMap } from "./error";
import type { AoiFeature, Coordinate, Polygon } from "../types/aoi";
import type { AnnotationFeature, LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import type { ProjectPhotoSessionsSummary } from "../types/session";
import { photoFrameArgs, type PhotoFrame } from "../lib/photoFootprint";

import type { LayerPayload } from "../types/map";
import type {
  DeleteOrthoSummary,
  GeotiffInspectionResult,
  ImportDualModeParams,
  JobRecord,
  StoredImageMetadata,
  UpdateOrthoImageParams,
} from "../types/storage";
import type {
  DeleteSpatialResultSummary,
  SpatialResultSummary,
  UpdateSpatialResultPayload,
} from "../types/spatialResult";

/**
 * Calculates the great-circle distance between two points (Haversine).
 *
 * @param pointA — `[longitude, latitude]` of the first point.
 * @param pointB — `[longitude, latitude]` of the second point.
 * @returns Distance in **meters**.
 */
export async function measureDistance(pointA: Coordinate, pointB: Coordinate): Promise<number> {
  const res = await invokeMap<number | { distanceMeters: number }>("measure_distance", {
    request: { pointA, pointB },
    pointA,
    pointB,
  });
  if (typeof res === "number") return res;
  return res?.distanceMeters ?? 0;
}

/**
 * Calculates the area of a polygon (spherical excess, WGS84).
 *
 * @param polygon — GeoJSON-style polygon rings.
 * @returns Area in **square meters**.
 */
export async function measureArea(polygon: Polygon): Promise<number> {
  const res = await invokeMap<number | { areaSquareMeters: number }>("measure_area", {
    request: { polygon },
    polygon,
  });
  if (typeof res === "number") return res;
  return res?.areaSquareMeters ?? 0;
}

/**
 * Calculates the perimeter of a polygon.
 *
 * @param polygon — GeoJSON-style polygon rings.
 * @returns Perimeter in **meters**.
 */
export async function measurePerimeter(polygon: Polygon): Promise<number> {
  const res = await invokeMap<number | { perimeterMeters: number }>("measure_perimeter", {
    request: { polygon },
    polygon,
  });
  if (typeof res === "number") return res;
  return res?.perimeterMeters ?? 0;
}

interface ScopedEntityQueryOptions {
  projectId?: string | null;
  sessionId?: string | null;
  projectLevelOnly?: boolean;
  includeArchived?: boolean;
}

/**
 * Creates and persists an AOI GeoJSON Feature atomically in a single IPC call.
 */
export async function saveNewAoi(args: {
  aoiId: string;
  projectId?: string | null;
  sessionId?: string | null;
  name: string;
  aoiType?: string;
  polygon: Polygon;
  createdAt?: string;
}): Promise<AoiFeature> {
  const res = await invokeMap<AoiFeature | { aoi: AoiFeature }>("save_aoi", {
    request: args,
  });
  return res && "aoi" in res ? res.aoi : res;
}

/**
 * Persists or updates an AOI in SQLite using the flat relational SaveAoiRequest DTO.
 */
export async function saveAoi(aoi: AoiFeature): Promise<AoiFeature> {
  const request = {
    aoiId: aoi.properties.aoi_id,
    projectId: aoi.properties.project_id,
    sessionId: aoi.properties.session_id,
    name: aoi.properties.name,
    aoiType: aoi.properties.aoi_type ?? undefined,
    polygon: aoi.geometry.coordinates,
    createdAt: aoi.properties.created_at,
  };
  const res = await invokeMap<AoiFeature | { aoi: AoiFeature }>("save_aoi", {
    request,
  });
  return res && "aoi" in res ? res.aoi : res;
}

/**
 * Retrieves saved AOIs from SQLite, optionally scoped by project, session, and archive status.
 */
export async function getSavedAois(options?: ScopedEntityQueryOptions): Promise<AoiFeature[]> {
  const payload = options
    ? {
        projectId: options.projectId ?? null,
        sessionId: options.sessionId ?? null,
        projectLevelOnly: options.projectLevelOnly ?? false,
        includeArchived: options.includeArchived ?? false,
      }
    : undefined;
  const res = await invokeMap<AoiFeature[] | { aois: AoiFeature[]; total: number }>(
    "get_saved_aois",
    payload,
  );
  if (Array.isArray(res)) return res;
  return res?.aois ?? [];
}

/**
 * Deletes a saved AOI from storage by its ID.
 */
export async function deleteSavedAoi(aoiId: string): Promise<boolean> {
  const res = await invokeMap<boolean | { success: boolean; aoiId: string }>("delete_saved_aoi", {
    request: { aoiId },
    aoiId,
    aoi_id: aoiId,
  });
  if (typeof res === "boolean") return res;
  return res?.success ?? false;
}

/**
 * Retrieves saved spatial results from SQLite, scoped by active `projectId` (hiding archived sessions).
 */
export async function getSavedSpatialResults(
  projectId?: string | null,
  includeArchived = false,
): Promise<LayerPayload[]> {
  const payload =
    projectId !== undefined
      ? { projectId: projectId ?? null, includeArchived }
      : { includeArchived };
  const res = await invokeMap<LayerPayload[] | { results: LayerPayload[]; total: number }>(
    "get_saved_spatial_results",
    payload,
  );
  if (Array.isArray(res)) return res;
  return res?.results ?? [];
}

/**
 * Deletes a saved spatial result from storage by its layer ID.
 */
export function deleteSavedSpatialResult(layerId: string): Promise<boolean> {
  return invokeMap<boolean>("delete_saved_spatial_result", { layerId });
}

export async function createAnnotation(args: {
  annotationId?: string;
  id?: string;
  projectId?: string | null;
  sessionId?: string | null;
  text: string;
  geometry: AnnotationFeature["geometry"];
  createdAt: string;
}): Promise<AnnotationFeature> {
  const finalId = args.id || args.annotationId || "";
  const payload = {
    annotationId: finalId,
    annotation_id: finalId,
    projectId: args.projectId ?? null,
    sessionId: args.sessionId ?? null,
    text: args.text,
    geometry: args.geometry,
    createdAt: args.createdAt,
    created_at: args.createdAt,
  };
  const res = await invokeMap<AnnotationFeature | { annotation: AnnotationFeature }>(
    "create_annotation_cmd",
    {
      request: {
        annotationId: finalId,
        projectId: args.projectId ?? null,
        sessionId: args.sessionId ?? null,
        text: args.text,
        geometry: args.geometry,
        createdAt: args.createdAt,
      },
      ...payload,
    },
  );
  return res && "annotation" in res ? res.annotation : res;
}

/**
 * Retrieves saved annotations from SQLite, optionally scoped by project, session, and archive status.
 */
export async function getSavedAnnotations(
  options?: ScopedEntityQueryOptions,
): Promise<AnnotationFeature[]> {
  const payload = options
    ? {
        projectId: options.projectId ?? null,
        sessionId: options.sessionId ?? null,
        projectLevelOnly: options.projectLevelOnly ?? false,
        includeArchived: options.includeArchived ?? false,
      }
    : undefined;
  const res = await invokeMap<
    AnnotationFeature[] | { annotations: AnnotationFeature[]; total: number }
  >("get_saved_annotations", payload);
  if (Array.isArray(res)) return res;
  return (res as { annotations?: AnnotationFeature[] })?.annotations ?? [];
}

/**
 * Updates an existing annotation.
 */
export function updateAnnotation(annotation: AnnotationFeature): Promise<AnnotationFeature> {
  return invokeMap<AnnotationFeature>("update_annotation_cmd", {
    request: { annotation },
    annotation,
  });
}

/**
 * Deletes an annotation from storage by its ID.
 */
export async function deleteAnnotation(annotationId: string): Promise<boolean> {
  const res = await invokeMap<boolean | { success: boolean; annotationId: string }>(
    "delete_annotation_cmd",
    {
      request: { annotationId },
      annotationId,
      annotation_id: annotationId,
    },
  );
  if (typeof res === "boolean") return res;
  return res?.success ?? false;
}

interface GetProjectPhotosOptions {
  projectId?: string | null;
  sessionId?: string | null;
  sessionIds?: string[];
  latestPopulatedSessionOnly?: boolean;
  includeArchived?: boolean;
}

interface RawPhotoMetadata {
  id?: string;
  session_id?: string | null;
  image_id?: string | null;
  file_name: string;
  latitude: number;
  longitude: number;
  altitude_agl?: number | null;
  heading_deg?: number | null;
  thumbnail_path?: string | null;
  thumbnail_url?: string | null;
  file_path?: string | null;
  file_size?: number | null;
  width?: number | null;
  height?: number | null;
  gsd_m?: number | null;
  gsd_source?: string | null;
  footprint_bounds?: number[] | null;
}

function normalizePhotoMetadata(row: RawPhotoMetadata): DroneImageMetadata {
  const imageId = row.image_id || row.id || row.file_name;
  const resolvedPath = row.file_path || row.thumbnail_path || undefined;
  return {
    image_id: imageId,
    session_id: row.session_id ?? null,
    file_name: row.file_name,
    latitude: row.latitude,
    longitude: row.longitude,
    altitude_agl: typeof row.altitude_agl === "number" ? row.altitude_agl : 0,
    heading_deg: typeof row.heading_deg === "number" ? row.heading_deg : null,
    thumbnail_url: row.thumbnail_url ?? "",
    file_path: resolvedPath,
    file_size: row.file_size ?? null,
    width: row.width ?? null,
    height: row.height ?? null,
    gsd_m: typeof row.gsd_m === "number" && row.gsd_m > 0 ? row.gsd_m : null,
    gsd_source:
      typeof row.gsd_source === "string" && row.gsd_source.trim() !== "" ? row.gsd_source : null,
    footprint_bounds: lonLatBounds(row.footprint_bounds),
  };
}

/**
 * Fetches the active flight session summary (including geotagged photo counts & archived session count)
 * for a given project via the `get_project_photo_sessions` command.
 */
export async function getProjectPhotoSessions(
  projectId?: string | null,
): Promise<ProjectPhotoSessionsSummary> {
  const empty: ProjectPhotoSessionsSummary = {
    project_id: projectId ?? null,
    active_sessions: [],
    archived_session_count: 0,
    default_session_id: null,
  };
  if (!projectId) return empty;
  return invokeMap<ProjectPhotoSessionsSummary>("get_project_photo_sessions", {
    projectId,
  }).catch(() => empty);
}

/**
 * Fetches drone photo markers from SQLite (Module 1 `image` source)
 * via the centralized `get_photos` command.
 */
export async function getProjectImageMarkers(
  options?: GetProjectPhotosOptions,
): Promise<DroneImageMetadata[]> {
  const args: Record<string, unknown> = {};
  if (options?.projectId) {
    args.projectId = options.projectId;
  }
  if (options?.sessionId) {
    args.sessionId = options.sessionId;
  }
  if (options?.sessionIds && options.sessionIds.length > 0) {
    args.sessionIds = options.sessionIds;
  }
  if (options?.latestPopulatedSessionOnly !== undefined) {
    args.latestPopulatedSessionOnly = options.latestPopulatedSessionOnly;
  }
  if (options?.includeArchived !== undefined) {
    args.includeArchived = options.includeArchived;
  }

  const res = await invokeMap<RawPhotoMetadata[] | { photos: RawPhotoMetadata[]; total: number }>(
    "get_photos",
    Object.keys(args).length > 0 ? args : undefined,
  ).catch(() => []);
  const rows = Array.isArray(res) ? res : ((res as { photos?: RawPhotoMetadata[] })?.photos ?? []);
  return rows.map(normalizePhotoMetadata);
}

interface InstanceStatus {
  is_primary: boolean;
  is_read_only: boolean;
}

/**
 * Checks whether the current instance is primary or secondary (read-only).
 */
export function getInstanceStatus(): Promise<InstanceStatus> {
  return invokeMap<InstanceStatus>("get_instance_status").catch(() => ({
    is_primary: false,
    is_read_only: true,
  }));
}

/**
 * Fetches the layer list from storage (delegates to `get_saved_layers`),
 * filtered by the active `projectId` for orthomosaic/raster & photo session layers.
 */
export async function getInitialMapLayers(projectId?: string | null): Promise<LayerState[]> {
  const res = await invokeMap<LayerState[] | { layers: LayerState[]; total: number }>(
    "get_saved_layers",
    { projectId: projectId ?? null },
  ).catch(() => []);
  if (Array.isArray(res)) return res;
  return (res as { layers?: LayerState[] })?.layers ?? [];
}

/**
 * Lazily persists/updates a single layer's state (`is_visible`, `opacity`, `z_index`) to SQLite.
 */
export function upsertLayerState(layer: LayerState): Promise<LayerState> {
  return invokeMap<LayerState>("upsert_layer_state", { layer });
}

/**
 * Persists the stacking order (`z_index`) of all layers to SQLite in a single ACID transaction.
 */
export function saveLayersOrder(layers: LayerState[]): Promise<void> {
  return invokeMap<void>("save_layers_order", { layers });
}

/**
 * Lists stored orthomosaic images for the active project.
 */
export async function listOrthoImages(projectId?: string | null): Promise<StoredImageMetadata[]> {
  const res = await invokeMap<
    StoredImageMetadata[] | { images: StoredImageMetadata[]; total: number }
  >("list_ortho_images", { projectId: projectId ?? null });
  if (Array.isArray(res)) return res;
  return res?.images ?? [];
}

/**
 * Fetches metadata for a single orthomosaic image by ID.
 */
export async function getOrthoImage(id: string): Promise<StoredImageMetadata> {
  const res = await invokeMap<StoredImageMetadata | { image: StoredImageMetadata }>(
    "get_ortho_image",
    {
      request: { id },
      id,
    },
  );
  return res && "image" in res ? res.image : res;
}

/**
 * Updates the filename and/or bounding box coordinates of an orthomosaic image.
 */
export async function updateOrthoImage(
  params: UpdateOrthoImageParams,
): Promise<StoredImageMetadata> {
  const payload = {
    id: params.id,
    filename: params.filename,
    west: params.west,
    south: params.south,
    east: params.east,
    north: params.north,
  };
  const res = await invokeMap<StoredImageMetadata | { image: StoredImageMetadata }>(
    "update_ortho_image",
    {
      request: { payload },
      payload,
    },
  );
  return res && "image" in res ? res.image : res;
}

/**
 * Fetches the cascade deletion summary (linked layers and annotations) before delete confirmation.
 */
export async function getOrthoCascadeSummary(id: string): Promise<DeleteOrthoSummary> {
  const res = await invokeMap<DeleteOrthoSummary | { summary: DeleteOrthoSummary }>(
    "get_ortho_cascade_summary",
    {
      request: { id },
      id,
    },
  );
  return res && "summary" in res ? res.summary : res;
}

/**
 * Permanently deletes an orthomosaic image (2-phase with rollback on failure).
 */
export async function deleteOrthoImage(id: string): Promise<DeleteOrthoSummary> {
  const res = await invokeMap<DeleteOrthoSummary | { summary: DeleteOrthoSummary }>(
    "delete_ortho_image",
    {
      request: { id },
      id,
    },
  );
  return res && "summary" in res ? res.summary : res;
}

/**
 * Starts an asynchronous dual-mode orthomosaic image import (Option A or Option B).
 * Returns a unique `job_id` to poll status or cancel the job.
 */
export async function startImportOrthoJob(params: ImportDualModeParams): Promise<string> {
  const payload = {
    mode: params.mode,
    file_path: params.filePath,
    save_original: params.saveOriginal,
    manual_bounds: params.manualBounds,
    custom_filename: params.customFilename,
    project_id: params.projectId ?? null,
  };
  const res = await invokeMap<string | { jobId: string }>("start_import_ortho_job", {
    request: { payload },
    payload,
  });
  if (typeof res === "string") return res;
  return res?.jobId ?? "";
}

/**
 * Cancels an in-progress orthomosaic image import job.
 */
export function cancelImportJob(jobId: string): Promise<void> {
  return invokeMap<void>("cancel_import_job", {
    request: { jobId },
    jobId,
    job_id: jobId,
  });
}

/**
 * Fetches the current import job status and progress percentage from the backend.
 */
export async function getImportJobStatus(jobId: string): Promise<JobRecord> {
  const res = await invokeMap<JobRecord | { record: JobRecord }>("get_import_job_status", {
    request: { jobId },
    jobId,
    job_id: jobId,
  });
  return res && "record" in res ? res.record : res;
}

/**
 * Performs pre-import validation on a GeoTIFF header and extracts its projection/bounding box.
 */
export function inspectGeotiffHeader(filePath: string): Promise<GeotiffInspectionResult> {
  return invokeMap<GeotiffInspectionResult>("inspect_geotiff_header", {
    request: { filePath },
    filePath,
    file_path: filePath,
  });
}

// ── Spatial Results (Analysis Results) ──────────────────────────────────────

/**
 * Fetches project-scoped spatial analytics result summaries from SQLite.
 */
export async function getSavedSpatialResultsSummary(
  projectId?: string | null,
  includeArchived = false,
): Promise<SpatialResultSummary[]> {
  const payload =
    projectId !== undefined
      ? { projectId: projectId ?? null, includeArchived }
      : { includeArchived };
  const res = await invokeMap<
    SpatialResultSummary[] | { summaries: SpatialResultSummary[]; total: number }
  >("get_saved_spatial_results_summary", payload);
  if (Array.isArray(res)) return res;
  return res?.summaries ?? [];
}

/**
 * Fetches full details of a single spatial analytics result by `layer_id`.
 */
export function getSavedSpatialResult(layerId: string): Promise<LayerPayload> {
  return invokeMap<LayerPayload>("get_saved_spatial_result", { layerId });
}

/**
 * Updates safe fields of a spatial analytics result (`name`, `display_color`, `icon`).
 */
export function updateSavedSpatialResult(
  payload: UpdateSpatialResultPayload,
): Promise<LayerPayload> {
  return invokeMap<LayerPayload>("update_saved_spatial_result", { payload });
}

/**
 * Counts dependent layers before showing the delete confirmation dialog.
 */
export function countSpatialResultDependents(id: string): Promise<DeleteSpatialResultSummary> {
  return invokeMap<DeleteSpatialResultSummary>("count_spatial_result_dependents", { id });
}

/**
 * Fetches the canonical absolute path of `map_storage` from the backend.
 */
export function getStorageRootPath(): Promise<string> {
  return invokeMap<string>("get_storage_root_path");
}

interface AoiOrthoClipResult {
  clippedImagePath: string;
  mimeType: string;
  /** WGS84 `[min_lon, min_lat, max_lon, max_lat]` of the cropped PNG. */
  bounds: [number, number, number, number];
  width: number;
  height: number;
  gsdM: number;
  centerLat: number;
  centerLon: number;
  wasDownscaled: boolean;
}

/**
 * Clips a PNG sub-image from an orthomosaic to the AOI polygon for single-image plugin execution.
 */
export function prepareAoiOrthoClip(params: {
  orthoId: string;
  aoiId: string;
  polygonCoords: [number, number][];
}): Promise<AoiOrthoClipResult> {
  return invokeMap<AoiOrthoClipResult>("prepare_aoi_ortho_clip", {
    orthoId: params.orthoId,
    aoiId: params.aoiId,
    polygonCoords: params.polygonCoords,
  });
}

interface PublishPluginRunParams {
  result: unknown;
  layerName?: string | null;
  imageId?: string | null;
  projectId?: string | null;
  sessionId?: string | null;
  pluginId?: string | null;
  aoiId?: string | null;
  aoiName?: string | null;
  /** Frame of the flight photo the run used; turns its output onto the map. */
  photoFrame?: PhotoFrame | null;
}

/**
 * Publishes plugin execution output to Module 03 spatial result storage and emits
 * the `spatial_result:saved` event so the layer renders immediately in Map Explorer.
 */
export function publishPluginRun(params: PublishPluginRunParams): Promise<LayerPayload[]> {
  return invokeMap<LayerPayload[]>("publish_plugin_run", {
    result: params.result,
    layerName: params.layerName ?? null,
    imageId: params.imageId ?? null,
    projectId: params.projectId ?? null,
    sessionId: params.sessionId ?? null,
    pluginId: params.pluginId ?? null,
    aoiId: params.aoiId ?? null,
    aoiName: params.aoiName ?? null,
    photoFrame: photoFrameArgs(params.photoFrame),
  });
}
