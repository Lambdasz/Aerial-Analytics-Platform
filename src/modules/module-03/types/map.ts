/**
 * Spatial data contracts received from the Rust backend via Tauri.
 *
 * Covers only the analytics modules within project scope:
 * - Module 4 (RGB Vegetation Detection)  → VegetationProperties
 * - Module 7 (Tree Detection & Counting) → TreeProperties
 * - Module 8 (Land-Cover Classification) → LandCoverProperties
 *
 * Note: BuildingProperties is NOT included — individual building detection
 * is outside the scope of this project. Module 8 classifies land cover
 * visually (including 'built_area' as an area class, not individual building detection).
 */

import type { FieldDef } from "./spatialResult";

export interface MapLayerCommand {
  action: string;
  payload: LayerPayload;
}

export interface LayerPayload {
  layer_id: string;
  project_id?: string | null;
  session_id?: string | null;
  layer_name: string;
  display_preference: LayerDisplayMode;
  spatial_results: SpatialResult[];
  updated_at?: string;
  concurrency_token?: string;
  /** Flattened fields from `sp_result.extra` (sent directly by the Rust backend). */
  metrics?: Record<string, unknown> | null;
  plugin_execution_id?: string | null;
  aoi_id?: string | null;
  aoi_name?: string | null;
}

export type LayerDisplayMode =
  | {
      type: "polygon";
      color: string;
      opacity: number;
      image_url?: string | null;
      fields?: FieldDef[] | null;
    }
  | {
      type: "point";
      color: string;
      icon: string;
      image_url?: string | null;
      fields?: FieldDef[] | null;
    }
  | {
      type: "line";
      color: string;
      weight: number;
      image_url?: string | null;
      fields?: FieldDef[] | null;
    }
  | {
      type: "image_overlay";
      image_url: string;
      opacity: number;
      bounds: [[number, number], [number, number]];
      /** Clockwise turn about the centre of `bounds` (a flight photo's heading). */
      rotation_deg?: number | null;
      fields?: FieldDef[] | null;
    };

export interface SpatialResult {
  source: string;
  geometry: SpatialGeometry;
  properties: Record<string, unknown>;
  image_url?: string;
  edited_fields?: string[] | null;
}

// Coordinates follow GeoJSON order: [longitude, latitude]
export type SpatialGeometry =
  | { type: "Point"; coordinates: [number, number] }
  | { type: "Polygon"; coordinates: number[][][] }
  | { type: "MultiPolygon"; coordinates: number[][][][] }
  | { type: "LineString"; coordinates: [number, number][] }
  | { type: "MultiLineString"; coordinates: [number, number][][] };

/**
 * Union of property types for all supported analytics results.
 * Matches the `SpatialProperties` enum in the Rust backend.
 */
export type SpatialProperties =
  TreeProperties | VegetationProperties | LandCoverProperties | InspectionPathProperties;

/** Module 7 — Tree Detection & Counting */
export interface TreeProperties {
  tree_id: string;
  confidence: number;
  height_est_m: number;
  image_url?: string;
}

/** Module 4 — RGB Vegetation Detection */
export interface VegetationProperties {
  /** Index type used: "ExG", "ExR", "VARI", etc. */
  vegetation_index_type: string;
  mean_greenness_score: number;
  area_sqm: number;
  image_url?: string;
}

/**
 * Module 8 — RGB Land-Cover Classification
 *
 * Possible classes: "vegetation", "bare_soil", "water", "built_area"
 * 'built_area' is a land-cover class (not individual building detection).
 */
export interface LandCoverProperties {
  land_cover_class: string;
  confidence: number;
  area_sqm: number;
  image_url?: string;
}

/** Inspection Path */
export interface InspectionPathProperties {
  path_id: string;
  type: string;
  length_m: number;
  image_url?: string;
}

/** Interactive spatial measurement tool mode on the map canvas. */
export type MeasurementMode = "off" | "distance" | "area" | "rectangle";

/** Point coordinate `[latitude, longitude]` for Leaflet interactions. */
export type LatLngPoint = readonly [number, number];

/** Geodesic calculation result from the Rust backend (`measure_distance`, `measure_area`, `measure_perimeter`). */
export interface MeasurementMetrics {
  readonly distanceMeters: number | null;
  readonly areaSquareMeters: number | null;
  readonly perimeterMeters: number | null;
}
