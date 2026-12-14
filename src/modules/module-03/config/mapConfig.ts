/**
 * Single source of truth for Module 3 map viewport, orthomosaic bounds, and defaults.
 *
 * Geographical location: Kariangau, Balikpapan, East Kalimantan, Indonesia.
 * Orthomosaic provenance: OpenAerialMap ID 600fcc9055481e0005e312a1 (EPSG:4326).
 */

export const KARIANGAU_BOUNDS = {
  west: 116.855973140003,
  south: -1.2243110280554836,
  east: 116.863202751651,
  north: -1.2186297002884836,
} as const;

/**
 * Orthomosaic image file size limit: maximum 50 MB (52,428,800 bytes).
 */
export const MAX_IMAGE_FILE_SIZE_BYTES = 50 * 1024 * 1024;

/**
 * Orthomosaic image dimension limit: maximum 16,384 pixels per side.
 */
export const MAX_IMAGE_DIMENSION_PX = 16384;

/**
 * Maximum file size limits for orthomosaic display preview images:
 * - JPEG: maximum 5 MB (5,242,880 bytes)
 * - PNG with Alpha / NoData: maximum 10 MB (10,485,760 bytes)
 * The overall display filter limit is 10 MB so alpha PNG images up to 10 MB still load.
 */
export const MAX_DISPLAY_FILE_SIZE_JPEG_BYTES = 5 * 1024 * 1024;
export const MAX_DISPLAY_FILE_SIZE_PNG_ALPHA_BYTES = 10 * 1024 * 1024;
export const MAX_DISPLAY_FILE_SIZE_BYTES = 10 * 1024 * 1024;

/**
 * Minimum zoom level to render drone orthomosaic imagery on the map (zoom >= 16).
 * If the user zooms out below level 16 (zoom < 16), the imagery will not be loaded/displayed.
 */
export const MIN_ORTHO_ZOOM = 16;

/**
 * Minimum zoom level to load and display drone flight photo overlays (zoom >= 16).
 * At zoom 15 and below (zoom < 16), photos are hidden and thumbnails are not loaded onto the map.
 */
export const MIN_FLIGHT_PHOTO_ZOOM = MIN_ORTHO_ZOOM;

export const DEFAULT_MAP_VIEW = {
  center: [-1.22147, 116.859588] as [number, number],
  zoom: 16,
  bounds: [
    [-1.2243110280554836, 116.855973140003],
    [-1.2186297002884836, 116.863202751651],
  ] as [[number, number], [number, number]],
} as const;

/**
 * Minimum zoom level to display area features (Polygon, Square, AOI, land-cover classification).
 * Below this level (zoom < 15), area polygon layers are hidden to keep the overview clean.
 */
export const MIN_POLYGON_FEATURE_ZOOM = 15;

/**
 * Minimum zoom level to display detailed point features (Point, Dot, Small Marker, Tree Detection, Point Annotation, Drone Photo Marker).
 * Below this level (zoom < 17), all detailed point markers are automatically hidden.
 */
export const MIN_POINT_FEATURE_ZOOM = 17;

export const MIN_FEATURE_ZOOM = MIN_POLYGON_FEATURE_ZOOM;

/**
 * Layer ID prefix for each active Module 1 flight photo session in Map Explorer.
 * Canonical format: `flight_session:<session_id>`.
 */
export const FLIGHT_SESSION_LAYER_PREFIX = "flight_session:";

/**
 * Layer ID prefix for Area of Interest (AOI) groups per Module 1 flight session.
 * Canonical format: `aoi_session:<session_id>`.
 */
export const AOI_SESSION_LAYER_PREFIX = "aoi_session:";

/**
 * Layer ID prefix for Spatial Annotation groups per Module 1 flight session.
 * Canonical format: `annotation_session:<session_id>`.
 */
export const ANNOTATION_SESSION_LAYER_PREFIX = "annotation_session:";

export const BASEMAPS = {
  osm: {
    name: "OpenStreetMap",
    url: "https://{s}.tile.openstreetmap.org/{z}/{x}/{y}.png",
    attribution:
      '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
    maxNativeZoom: 19,
  },
  satellite: {
    name: "Esri Satellite",
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    attribution:
      "Tiles &copy; Esri &mdash; Source: Esri, i-cubed, USDA, USGS, AEX, GeoEye, Getmapping, Aerogrid, IGN, IGP, UPR-EGP, and the GIS User Community",
    maxNativeZoom: 18,
  },
} as const;

export type BasemapKey = keyof typeof BASEMAPS;
