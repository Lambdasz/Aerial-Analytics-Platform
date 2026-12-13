import { isTauri } from "@tauri-apps/api/core";
import * as L from "leaflet";
import type { LayerPayload, SpatialResult, LayerDisplayMode } from "../../types/map";
import {
  getCachedStorageRoot,
  getFeatureDisplayName,
  resolveFeaturePhoto,
} from "../fieldResolution";
import { buildSpatialResultMiniPopupHtml } from "../popupHtml";
import { computeFeatureFocusTarget, computeLayerSpatialBounds } from "../spResultDetail";
import { estimatePolygonArea, isValidWgs84Bounds } from "../geoJson";
export { isValidWgs84Bounds };
import {
  resolveFeatureLineStyle,
  resolveFeaturePointColor,
  resolveFeaturePolygonStyle,
} from "../featureStyle";
import { setOverlayRotation } from "./rotatedImageOverlay";

/**
 * Mengubah path / URL citra overlay agar dapat ditampilkan secara reliabel oleh browser / Leaflet.
 */
export function resolveImageOverlayUrl(rawUrl: string, storageRoot?: string | null): string {
  if (!rawUrl) return rawUrl;
  const resolved = resolveFeaturePhoto(rawUrl, null, storageRoot);
  if (resolved) return resolved;

  const trimmed = rawUrl.trim().replace(/\\/g, "/");
  if (isTauri() && trimmed.includes("map_storage/") && !(storageRoot ?? getCachedStorageRoot())) {
    return "";
  }
  if (!/^(https?:\/\/|data:|\/|asset:)/i.test(trimmed)) {
    return `/${trimmed}`;
  }

  return trimmed;
}

/**
 * Menyusun URL citra orthomosaic yang dapat dirender oleh browser (JPG / PNG).
 * Jika thumbnail_url tidak ada dan fallback ke file_path berkas asli (yang mungkin berupa .tif/.tiff),
 * fungsi ini TIDAK akan menyusun 'display.tif' (karena browser tidak bisa merender TIFF),
 * melainkan mengarahkannya secara presisi ke 'display.jpg' atau 'display.png' pada direktori yang sama.
 */
export function resolveOrthoDisplayUrl(
  img: {
    id?: string;
    thumbnail_url?: string;
    file_path?: string;
    extension?: string;
  },
  storageRoot?: string | null,
): string | null {
  if (img.thumbnail_url && !/\.(tif|tiff)$/i.test(img.thumbnail_url)) {
    return resolveImageOverlayUrl(img.thumbnail_url, storageRoot) || null;
  }

  if (img.file_path) {
    const raw = img.file_path.trim().replace(/\\/g, "/");
    if (/\.(tif|tiff)$/i.test(raw)) {
      const lastSlash = raw.lastIndexOf("/");
      const baseDir = lastSlash !== -1 ? raw.substring(0, lastSlash) : "";
      // Gunakan display.png jika ekstensi citra png, selain itu default ke display.jpg
      const displayExt = img.extension?.toLowerCase() === "png" ? "png" : "jpg";
      return resolveImageOverlayUrl(`${baseDir}/display.${displayExt}`, storageRoot) || null;
    }
    return resolveImageOverlayUrl(raw, storageRoot) || null;
  }

  if (img.id) {
    const displayExt = img.extension?.toLowerCase() === "png" ? "png" : "jpg";
    return (
      resolveImageOverlayUrl(`/map_storage/images/${img.id}/display.${displayExt}`, storageRoot) ||
      null
    );
  }

  return null;
}

const AREA_CANDIDATE_KEYS = [
  "area_sqm",
  "affected_area_sqm",
  "area",
  "area_m2",
  "calculated_area_sq_m",
  "luas",
] as const;

function findPositiveNumericArea(properties: Record<string, unknown>): number | null {
  const matchedKey = AREA_CANDIDATE_KEYS.find((key) => {
    const val = properties[key];
    return typeof val === "number" && !Number.isNaN(val) && val > 0;
  });
  return matchedKey !== undefined ? (properties[matchedKey] as number) : null;
}

/**
 * Mengambil nilai luasan fitur dalam meter persegi (m²) dari properti atau geometri.
 */
export function resolveFeatureArea(
  properties: Record<string, unknown>,
  coordinates?: number[][][],
): number {
  return findPositiveNumericArea(properties) ?? estimatePolygonArea(coordinates);
}

/**
 * Mengambil nilai luasan MultiPolygon dalam meter persegi (m²).
 */
export function resolveMultiPolygonArea(
  properties: Record<string, unknown>,
  coordinates?: number[][][][],
): number {
  const direct = findPositiveNumericArea(properties);
  if (direct !== null) return direct;
  if (!coordinates || coordinates.length === 0) return 0;
  return coordinates.reduce((sum, polyCoords) => sum + estimatePolygonArea(polyCoords), 0);
}

/**
 * Membangun Leaflet Layer untuk satu fitur spasial GeoJSON.
 *
 * Deterministik, membuat objek mutable Leaflet (L.circleMarker, L.polyline, L.polygon, L.imageOverlay).
 */
export function buildFeatureLayer(
  result: SpatialResult,
  display: LayerDisplayMode,
  layerPane?: string,
): L.Layer | null {
  if (display.type === "image_overlay") {
    if (!isValidWgs84Bounds(display.bounds)) {
      console.warn(
        "Bounds citra overlay bukan WGS84 yang valid (mis. UTM), dilewati:",
        display.bounds,
      );
      return null;
    }
    const resolvedUrl = resolveImageOverlayUrl(display.image_url);
    const overlay = L.imageOverlay(resolvedUrl, display.bounds, {
      opacity: display.opacity,
      interactive: true,
      pane: layerPane ?? "orthoPane",
    });
    if (display.rotation_deg) setOverlayRotation(overlay, display.rotation_deg);
    return overlay;
  }

  switch (result.geometry.type) {
    case "Point": {
      const [lng, lat] = result.geometry.coordinates;
      if (display.type === "point") {
        const pointColor = resolveFeaturePointColor(result.properties, display);
        if (display.icon === "tree_marker") {
          const icon = L.divIcon({
            className: "aap-tree-marker",
            html: `<svg width="24" height="24" viewBox="0 0 24 24" fill="${pointColor}" stroke="#ffffff" stroke-width="1.5"><path d="M12 2L4 12h5v8h6v-8h5z"/></svg>`,
            iconSize: [24, 24],
            iconAnchor: [12, 24],
            popupAnchor: [0, -24],
          });
          return L.marker([lat, lng], { icon, pane: layerPane });
        }

        const marker = L.circleMarker([lat, lng], {
          pane: layerPane ?? "markerPane",
          color: "#ffffff",
          weight: 2,
          fillColor: pointColor,
          fillOpacity: 0.9,
          radius: 9,
        });

        marker.on("mouseover", () => {
          marker.bringToFront();
          marker.setStyle({ radius: 12, weight: 3 });
        });
        marker.on("mouseout", () => {
          marker.setStyle({ radius: 9, weight: 2 });
        });

        return marker;
      }
      return L.marker([lat, lng], { pane: layerPane });
    }
    case "LineString": {
      const latlngs = result.geometry.coordinates.map(
        ([lng, lat]) => [lat, lng] as [number, number],
      );
      const lineStyle = resolveFeatureLineStyle(result.properties, display);
      const polyline = L.polyline(latlngs, { ...lineStyle, pane: layerPane });
      (polyline as unknown as { _isLine: boolean })._isLine = true;
      return polyline;
    }
    case "MultiLineString": {
      const lines = result.geometry.coordinates.map((line) =>
        line.map(([lng, lat]) => [lat, lng] as [number, number]),
      );
      const lineStyle = resolveFeatureLineStyle(result.properties, display);
      const polyline = L.polyline(lines, { ...lineStyle, pane: layerPane });
      (polyline as unknown as { _isLine: boolean })._isLine = true;
      return polyline;
    }
    case "Polygon": {
      const rings = result.geometry.coordinates.map((ring) =>
        ring.map(([lng, lat]) => [lat, lng] as [number, number]),
      );
      const style = resolveFeaturePolygonStyle(result.properties, display);
      const poly = L.polygon(rings, { ...style, pane: layerPane });
      const area = resolveFeatureArea(result.properties, result.geometry.coordinates);
      (poly as unknown as { _calculatedArea: number; _baseFillOpacity: number })._calculatedArea =
        area;
      (poly as unknown as { _baseFillOpacity: number })._baseFillOpacity = style.fillOpacity;
      return poly;
    }
    case "MultiPolygon": {
      const polys = result.geometry.coordinates.map((poly) =>
        poly.map((ring) => ring.map(([lng, lat]) => [lat, lng] as [number, number])),
      );
      const style = resolveFeaturePolygonStyle(result.properties, display);
      const poly = L.polygon(polys, { ...style, pane: layerPane });
      const area = resolveMultiPolygonArea(result.properties, result.geometry.coordinates);
      (poly as unknown as { _calculatedArea: number; _baseFillOpacity: number })._calculatedArea =
        area;
      (poly as unknown as { _baseFillOpacity: number })._baseFillOpacity = style.fillOpacity;
      return poly;
    }
    default:
      return null;
  }
}

export interface LayerGroupBuildResult {
  group: L.LayerGroup;
  polygonGroup: L.LayerGroup;
  pointGroup: L.LayerGroup;
  pointLayers: L.Layer[];
}

/**
 * Membangun L.LayerGroup serta mengumpulkan referensi seluruh sub-layer titik (Point)
 * dan sub-layer area/poligon secara terpisah untuk mendukung filter LOD berbasis geometri.
 * Mengatur hierarki z-order otomatis: Poligon terluas di bawah, area dalam (lebih kecil)
 * di atas, garis di tengah, dan titik/dot di paling atas.
 * `rasterPane` is the Leaflet pane for an image-overlay result, so the layer list can
 * set its stacking order (see `lib/layerOrder.ts`).
 */
export function buildLayerGroupWithPoints(
  payload: LayerPayload,
  initialPointVisible: boolean = true,
  layerPane: string = "orthoPane",
): LayerGroupBuildResult {
  const group = L.layerGroup();
  const polygonGroup = L.layerGroup();
  const pointGroup = L.layerGroup();
  const pointLayers: L.Layer[] = [];

  if (payload.display_preference.type === "image_overlay") {
    if (isValidWgs84Bounds(payload.display_preference.bounds)) {
      const resolvedUrl = resolveImageOverlayUrl(payload.display_preference.image_url);
      const layer = L.imageOverlay(resolvedUrl, payload.display_preference.bounds, {
        opacity: payload.display_preference.opacity,
        interactive: true,
        pane: layerPane,
      });
      // Rasters from a turned flight photo are drawn turned with it.
      if (payload.display_preference.rotation_deg) {
        setOverlayRotation(layer, payload.display_preference.rotation_deg);
      }
      layer.on("click", (ev: L.LeafletMouseEvent) => {
        L.DomEvent.stopPropagation(ev.originalEvent);
      });
      layer.bindPopup(
        () => {
          // Evaluasi lazy: bounding box & center hanya dihitung saat user mengklik overlay
          const spatialBounds = computeLayerSpatialBounds(payload);
          return buildSpatialResultMiniPopupHtml({
            layerId: payload.layer_id,
            layerName: payload.layer_name,
            geomType: "ImageOverlay",
            displayColor: "#2ECC71",
            featureIndex: 0,
            featureCount: payload.spatial_results.length,
            featureLabel: null,
            aoiName: payload.aoi_name,
            center: spatialBounds?.center ?? null,
            bounds: spatialBounds,
            executionId: payload.plugin_execution_id ?? payload.spatial_results[0]?.source ?? null,
          });
        },
        { pane: "popupPane" },
      );
      group.addLayer(layer);
      polygonGroup.addLayer(layer);
    } else {
      console.warn(
        "Bounds image overlay bukan WGS84 yang sah (mis. UTM), dilewati:",
        payload.display_preference.bounds,
      );
    }
  } else {
    // Urutkan fitur spasial sambil menjaga `originalIndex` asli agar tombol Detail di mini-popup
    // langsung memilih fitur/sel yang tepat di `SpResultDetailModal`:
    // 1. Poligon terluas di paling bawah
    // 2. Poligon lebih kecil di atasnya
    // 3. Garis (LineString)
    // 4. Titik (Point)
    const indexedResults = payload.spatial_results
      .map((result, originalIndex) => ({ result, originalIndex }))
      .sort(({ result: a }, { result: b }) => {
        const typeRank = (t: string) =>
          t === "Polygon" || t === "MultiPolygon"
            ? 1
            : t === "LineString" || t === "MultiLineString"
              ? 2
              : 3;
        const rankA = typeRank(a.geometry.type);
        const rankB = typeRank(b.geometry.type);
        if (rankA !== rankB) return rankA - rankB;

        if (
          (a.geometry.type === "Polygon" || a.geometry.type === "MultiPolygon") &&
          (b.geometry.type === "Polygon" || b.geometry.type === "MultiPolygon")
        ) {
          const areaA =
            a.geometry.type === "Polygon"
              ? resolveFeatureArea(a.properties, a.geometry.coordinates)
              : resolveMultiPolygonArea(a.properties, a.geometry.coordinates);
          const areaB =
            b.geometry.type === "Polygon"
              ? resolveFeatureArea(b.properties, b.geometry.coordinates)
              : resolveMultiPolygonArea(b.properties, b.geometry.coordinates);
          // Area terbesar lebih dulu (bawah), area terkecil belakangan (atas)
          return areaB - areaA;
        }
        return 0;
      });

    const displayColor =
      "color" in payload.display_preference ? payload.display_preference.color : undefined;
    const geomType: "Polygon" | "Point" | "Line" =
      payload.display_preference.type === "point"
        ? "Point"
        : payload.display_preference.type === "line"
          ? "Line"
          : "Polygon";
    const featureCount = payload.spatial_results.length;

    indexedResults.forEach(({ result, originalIndex }) => {
      const layer = buildFeatureLayer(result, payload.display_preference, layerPane);
      if (layer) {
        layer.on("click", (ev: L.LeafletMouseEvent) => {
          L.DomEvent.stopPropagation(ev.originalEvent);
        });
        layer.bindPopup(
          () => {
            // Evaluasi lazy: koordinat center & bounds fitur hanya dihitung saat fitur diklik
            const target = computeFeatureFocusTarget(result);
            const featureBounds = target?.bounds
              ? {
                  minLat: target.bounds[0][0],
                  minLon: target.bounds[0][1],
                  maxLat: target.bounds[1][0],
                  maxLon: target.bounds[1][1],
                }
              : null;
            return buildSpatialResultMiniPopupHtml({
              layerId: payload.layer_id,
              layerName: payload.layer_name,
              geomType,
              displayColor,
              featureIndex: originalIndex,
              featureCount,
              featureLabel: featureCount > 1 ? getFeatureDisplayName(result, originalIndex) : null,
              aoiName: payload.aoi_name,
              center: target?.center ?? null,
              bounds: featureBounds,
              executionId: payload.plugin_execution_id ?? result.source ?? null,
            });
          },
          { pane: "popupPane" },
        );
        if (result.geometry.type === "Point") {
          pointLayers.push(layer);
          pointGroup.addLayer(layer);
          if (initialPointVisible) {
            group.addLayer(layer);
          }
        } else {
          polygonGroup.addLayer(layer);
          group.addLayer(layer);
        }
      }
    });
  }

  return { group, polygonGroup, pointGroup, pointLayers };
}
