import "./leaflet-setup";

// Main public component (Composition Root)
export { MapExplorer } from "./MapExplorer";
export type { MapExplorerProps } from "./MapExplorer";

// Full module page
export { Module03Page } from "./pages/Module03Page";

// Toolbar & AOI / Annotation layers
export { AoiToolbar } from "./organisms/AoiToolbar";
export { SavedAoiLayer } from "./organisms/SavedAoiLayer";
export { AnnotationLayer } from "./organisms/AnnotationLayer";
export { useAnnotations } from "./hooks/useAnnotations";
export {
  buildSpatialResultMiniPopupHtml,
  buildAoiPopupHtml,
  buildAnnotationPopupHtml,
} from "./lib/popupHtml";

// Zoom threshold configuration
export {
  MIN_POLYGON_FEATURE_ZOOM,
  MIN_POINT_FEATURE_ZOOM,
  MIN_FEATURE_ZOOM,
} from "./config/mapConfig";

// Public spatial type contract exports
export type { DroneImageMetadata } from "./types/marker";
export type { LayerState, AnnotationFeature, SpatialGeometry } from "./types/layer";
export type {
  Coordinate,
  Polygon,
  AoiFeature,
  AoiProperties,
  MeasurementResult,
} from "./types/aoi";
export type {
  MapLayerCommand,
  LayerPayload,
  LayerDisplayMode,
  SpatialResult,
  SpatialProperties,
} from "./types/map";
export type { ImageCategory, StoredImageMetadata } from "./types/storage";
