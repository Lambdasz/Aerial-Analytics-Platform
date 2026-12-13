export type LayerState = {
  layer_id: string;
  layer_name: string;
  category: string;
  is_visible: boolean;
  opacity: number;
  z_index: number;
  source_type?: string;
  source_id?: string;
  project_id?: string | null;
  session_id?: string | null;
};

export type AnnotationFeature = {
  id: string;
  project_id?: string | null;
  session_id?: string | null;
  schema_version?: number;
  text: string;
  geometry: SpatialGeometry;
  created_at: string;
  calculated_area_sq_m?: number | null;
  calculated_length_m?: number | null;
  /** Backward compatibility alias */
  annotation_id?: string;
};

export type SpatialGeometry =
  | {
      type: "Point";
      coordinates: [number, number];
    }
  | {
      type: "Polygon";
      coordinates: number[][][];
    }
  | {
      type: "LineString";
      coordinates: [number, number][];
    };

export type AnnotationGeomType = "Point" | "LineString" | "Polygon";
