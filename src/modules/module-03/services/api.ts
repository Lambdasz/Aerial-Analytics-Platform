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

export interface ScopedEntityQueryOptions {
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

export interface GetProjectPhotosOptions {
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
    footprint_bounds: lonLatBounds(row.footprint_bounds),
  };
}

/**
 * Mengambil ringkasan sesi penerbangan aktif (beserta jumlah foto geotagged & jumlah sesi archived)
 * untuk proyek tertentu melalui command `get_project_photo_sessions`.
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
 * Mengambil marker foto drone dari SQLite (sumber `image` Modul 1)
 * melalui command terpusat `get_photos`.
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

export interface InstanceStatus {
  is_primary: boolean;
  is_read_only: boolean;
}

/**
 * Memeriksa apakah instansi saat ini primer atau sekunder (hanya-baca).
 */
export function getInstanceStatus(): Promise<InstanceStatus> {
  return invokeMap<InstanceStatus>("get_instance_status").catch(() => ({
    is_primary: false,
    is_read_only: true,
  }));
}

/**
 * Mengambil daftar layer dari storage (delegasi ke `get_saved_layers`),
 * tersaring sesuai `projectId` aktif untuk layer orthomosaic/raster & sesi foto.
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
 * Menyimpan/memperbarui status satu layer (`is_visible`, `opacity`, `z_index`) secara lazy ke SQLite.
 */
export function upsertLayerState(layer: LayerState): Promise<LayerState> {
  return invokeMap<LayerState>("upsert_layer_state", { layer });
}

/**
 * Menyimpan urutan tumpuk (`z_index`) seluruh layer ke SQLite dalam satu transaksi ACID.
 */
export function saveLayersOrder(layers: LayerState[]): Promise<void> {
  return invokeMap<void>("save_layers_order", { layers });
}

/**
 * Mengambil daftar citra orthomosaic yang tersimpan di storage untuk proyek aktif.
 */
export async function listOrthoImages(projectId?: string | null): Promise<StoredImageMetadata[]> {
  const res = await invokeMap<
    StoredImageMetadata[] | { images: StoredImageMetadata[]; total: number }
  >("list_ortho_images", { projectId: projectId ?? null });
  if (Array.isArray(res)) return res;
  return res?.images ?? [];
}

/**
 * Mengambil metadata satu citra orthomosaic berdasarkan ID.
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
 * Memperbarui nama dan/atau koordinat bounds citra orthomosaic.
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
 * Mengambil ringkasan data cascade (layer dan anotasi terikat) sebelum konfirmasi hapus.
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
 * Menghapus satu citra orthomosaic secara tuntas (2 fase dengan rollback jika gagal).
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
 * Memulai proses impor citra orthomosaic dual-mode (Opsi A atau Opsi B) secara asinkron.
 * Mengembalikan `job_id` unik untuk memantau status atau membatalkan proses.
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
 * Membatalkan proses impor citra orthomosaic yang sedang berlangsung.
 */
export function cancelImportJob(jobId: string): Promise<void> {
  return invokeMap<void>("cancel_import_job", {
    request: { jobId },
    jobId,
    job_id: jobId,
  });
}

/**
 * Mengambil status pekerjaan impor dan persentase progres saat ini dari backend.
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
 * Melakukan validasi awal header GeoTIFF dan mengekstrak proyeksi/bounding box sebelum impor dimulai.
 */
export function inspectGeotiffHeader(filePath: string): Promise<GeotiffInspectionResult> {
  return invokeMap<GeotiffInspectionResult>("inspect_geotiff_header", {
    request: { filePath },
    filePath,
    file_path: filePath,
  });
}

// ── Spatial Results (Hasil Analisis) ────────────────────────────────────────

/**
 * Mengambil ringkasan hasil analitik spasial berbasis proyek dari SQLite.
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
 * Mengambil detail lengkap satu hasil analitik spasial berdasarkan layer_id.
 */
export function getSavedSpatialResult(layerId: string): Promise<LayerPayload> {
  return invokeMap<LayerPayload>("get_saved_spatial_result", { layerId });
}

/**
 * Memperbarui field aman hasil analitik spasial (name, display_color, icon).
 */
export function updateSavedSpatialResult(
  payload: UpdateSpatialResultPayload,
): Promise<LayerPayload> {
  return invokeMap<LayerPayload>("update_saved_spatial_result", { payload });
}

/**
 * Menghitung dependensi layer terkait sebelum dialog konfirmasi hapus.
 */
export function countSpatialResultDependents(id: string): Promise<DeleteSpatialResultSummary> {
  return invokeMap<DeleteSpatialResultSummary>("count_spatial_result_dependents", { id });
}

/**
 * Mengambil canonical path absolut map_storage dari backend.
 */
export function getStorageRootPath(): Promise<string> {
  return invokeMap<string>("get_storage_root_path");
}

export interface AoiOrthoClipResult {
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
 * Memotong sub-citra PNG dari orthomosaic sesuai poligon AOI untuk eksekusi plugin single-image.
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

export interface PublishPluginRunParams {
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
 * Mempublikasikan hasil eksekusi plugin ke storage hasil spasial Modul 03 dan menyiarkan
 * event `spatial_result:saved` agar layer langsung dirender di Map Explorer.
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
