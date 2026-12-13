import { describe, expect, it, vi } from "vitest";
import type { LayerPayload, SpatialResult } from "../types/map";

vi.mock("./leaflet/spatialLayerBuilder", () => ({
  resolveOrthoDisplayUrl: () => null,
}));

import { buildSpatialResultMiniPopupHtml } from "./popupHtml";
import { getFeatureDisplayName, resolveDisplayFields } from "./fieldResolution";
import {
  computeFeatureFocusTarget,
  computeLayerSpatialBounds,
  extractLayerContext,
  extractLayerMetrics,
  hasMeaningfulFeatureProperties,
  inferMetricUnit,
  iterGeometryCoords,
  resolveDetailFields,
  resolveDetailImageUrl,
} from "./spResultDetail";

function makeOverlayLayer(overrides: Partial<LayerPayload> = {}): LayerPayload {
  return {
    layer_id: "ov_m4_01",
    layer_name: "Vegetation Mask (ExG)",
    display_preference: {
      type: "image_overlay",
      image_url: "map_storage/overlays/ov_m4_01.png",
      opacity: 0.75,
      bounds: [
        [-1.23, 116.84],
        [-1.22, 116.85],
      ],
      fields: null,
    },
    spatial_results: [
      {
        source: "exec_m4",
        geometry: {
          type: "Polygon",
          coordinates: [
            [
              [116.84, -1.23],
              [116.85, -1.23],
              [116.85, -1.22],
              [116.84, -1.22],
              [116.84, -1.23],
            ],
          ],
        },
        properties: {},
      },
    ],
    aoi_id: "aoi_1",
    aoi_name: "  Blok Utara  ",
    plugin_execution_id: "exec_m4_123",
    metrics: {
      green_coverage: 42.5,
      method_used: "ExG",
      avg_confidence: null,
      custom_area_m2: 1200,
      nested_skip: { a: 1 },
    },
    ...overrides,
  };
}

function makeTreeVectorLayer(overrides: Partial<LayerPayload> = {}): LayerPayload {
  return {
    layer_id: "vec_m7_01",
    layer_name: "Tree Detections",
    display_preference: {
      type: "point",
      color: "#16a34a",
      icon: "tree",
      image_url: null,
      fields: [
        { key: "tree_id", label: "Tree ID", visible: true, custom: false, kind: "text" },
        { key: "confidence", label: "Confidence", visible: true, custom: false, kind: "number" },
        {
          key: "height_est_m",
          label: "Estimated height",
          unit: "m",
          visible: true,
          custom: false,
          kind: "number",
        },
        {
          key: "internal_code",
          label: "Internal Code",
          visible: false,
          custom: false,
          kind: "text",
        },
      ],
    },
    spatial_results: [
      {
        source: "exec_m7",
        geometry: { type: "Point", coordinates: [116.85, -1.22] },
        properties: {
          tree_id: "T-001",
          confidence: 0.91,
          height_est_m: 12.4,
          internal_code: "INT-1",
        },
      },
      {
        source: "exec_m7",
        geometry: { type: "Point", coordinates: [116.86, -1.21] },
        properties: {
          tree_id: "T-002",
          confidence: 0.84,
          height_est_m: 10.2,
          internal_code: "INT-2",
        },
      },
    ],
    metrics: {
      tree_count: 2,
      avg_confidence: 0.875,
      vigorous_pct: 70.1,
      yellowing_pct: 12.4,
      dominant_condition: "vigorous",
      empty_note: null,
    },
    ...overrides,
  };
}

describe("spResultDetail pure logic", () => {
  it("extractLayerContext trims AOI & execution metadata and returns nulls when absent", () => {
    const ctx = extractLayerContext(makeOverlayLayer());
    expect(ctx).toEqual({
      aoiName: "Blok Utara",
      aoiId: "aoi_1",
      executionId: "exec_m4_123",
    });

    const emptyCtx = extractLayerContext(
      makeTreeVectorLayer({ aoi_name: "   ", aoi_id: null, plugin_execution_id: undefined }),
    );
    expect(emptyCtx).toEqual({
      aoiName: null,
      aoiId: null,
      executionId: null,
    });
  });

  it("inferMetricUnit detects common suffixes accurately", () => {
    expect(inferMetricUnit("canopy_pct")).toBe("%");
    expect(inferMetricUnit("coverage_percentage")).toBe("%");
    expect(inferMetricUnit("plot_area_sqm")).toBe("m²");
    expect(inferMetricUnit("analysis_area_m2")).toBe("m²");
    expect(inferMetricUnit("gsd_m")).toBe("m/px");
    expect(inferMetricUnit("gsd_m_per_px")).toBe("m/px");
    expect(inferMetricUnit("heading_deg")).toBe("°");
    expect(inferMetricUnit("total_pixels")).toBe("px");
    expect(inferMetricUnit("canopy_height_m")).toBe("m");
    expect(inferMetricUnit("method_used")).toBeNull();
  });

  it("extractLayerMetrics dynamically formats metrics across plugins and drops nulls/objects", () => {
    const overlayMetrics = extractLayerMetrics(makeOverlayLayer());
    expect(overlayMetrics.map((m) => m.key)).toEqual([
      "green_coverage",
      "method_used",
      "custom_area_m2",
    ]);
    expect(overlayMetrics[0].unit).toBe("%");
    expect(overlayMetrics[0].formattedValue).toContain("%");
    expect(overlayMetrics[1].formattedValue).toBe("ExG");
    expect(overlayMetrics[2].unit).toBe("m²");

    const multiPluginMetrics = extractLayerMetrics(makeTreeVectorLayer());
    expect(multiPluginMetrics.map((m) => m.key)).toEqual([
      "tree_count",
      "avg_confidence",
      "vigorous_pct",
      "yellowing_pct",
      "dominant_condition",
    ]);
    expect(multiPluginMetrics.find((m) => m.key === "vigorous_pct")?.unit).toBe("%");
    expect(multiPluginMetrics.find((m) => m.key === "dominant_condition")?.formattedValue).toBe(
      "vigorous",
    );
  });

  it("resolveDetailImageUrl prioritizes feature photo, falls back to overlay/layer photo, and rejects unsafe schemes", () => {
    const overlay = makeOverlayLayer();
    expect(resolveDetailImageUrl(overlay, overlay.spatial_results[0])).toBe(
      "/map_storage/overlays/ov_m4_01.png",
    );

    const featWithPhoto: SpatialResult = {
      ...overlay.spatial_results[0],
      image_url: "map_storage/images/result_image/feat_01.jpg",
    };
    expect(resolveDetailImageUrl(overlay, featWithPhoto)).toBe(
      "/map_storage/images/result_image/feat_01.jpg",
    );

    const vecNoPhoto = makeTreeVectorLayer();
    expect(resolveDetailImageUrl(vecNoPhoto, vecNoPhoto.spatial_results[0])).toBeNull();

    const unsafeFeature: SpatialResult = {
      ...vecNoPhoto.spatial_results[0],
      image_url: "javascript:alert(1)",
    };
    expect(resolveDetailImageUrl(vecNoPhoto, unsafeFeature)).toBeNull();
  });

  it("resolveDetailFields and hasMeaningfulFeatureProperties handle empty raster properties and hidden fields", () => {
    const overlay = makeOverlayLayer();
    expect(hasMeaningfulFeatureProperties(overlay)).toBe(false);

    const trees = makeTreeVectorLayer();
    expect(hasMeaningfulFeatureProperties(trees)).toBe(true);

    const visibleOnly = resolveDetailFields(trees, false);
    expect(visibleOnly.fields).toHaveLength(3);
    expect(visibleOnly.hiddenCount).toBe(1);
    expect(visibleOnly.allFieldsCount).toBe(4);

    const withHidden = resolveDetailFields(trees, true);
    expect(withHidden.fields).toHaveLength(4);
    expect(withHidden.hiddenCount).toBe(1);
  });

  it("computeLayerSpatialBounds, computeFeatureFocusTarget, and iterGeometryCoords work across geometry types", () => {
    const overlayBounds = computeLayerSpatialBounds(makeOverlayLayer());
    expect(overlayBounds).not.toBeNull();
    expect(overlayBounds?.minLat).toBeCloseTo(-1.23, 6);
    expect(overlayBounds?.maxLon).toBeCloseTo(116.85, 6);
    expect(overlayBounds?.center[0]).toBeCloseTo(-1.225, 6);
    expect(overlayBounds?.center[1]).toBeCloseTo(116.845, 6);

    const treeBounds = computeLayerSpatialBounds(makeTreeVectorLayer());
    expect(treeBounds?.minLat).toBeCloseTo(-1.22, 6);
    expect(treeBounds?.maxLat).toBeCloseTo(-1.21, 6);
    expect(treeBounds?.minLon).toBeCloseTo(116.85, 6);
    expect(treeBounds?.maxLon).toBeCloseTo(116.86, 6);

    const pointTarget = computeFeatureFocusTarget(makeTreeVectorLayer().spatial_results[0]);
    expect(pointTarget).toEqual({ center: [-1.22, 116.85] });

    const lineFeature: SpatialResult = {
      source: "line_src",
      geometry: {
        type: "LineString",
        coordinates: [
          [116.8, -1.2],
          [116.9, -1.1],
        ],
      },
      properties: {},
    };
    const lineTarget = computeFeatureFocusTarget(lineFeature);
    expect(lineTarget?.bounds).toEqual([
      [-1.2, 116.8],
      [-1.1, 116.9],
    ]);

    // Verify lazy generator yields coordinates on demand without allocating full array
    const gen = iterGeometryCoords(lineFeature.geometry);
    expect(gen.next().value).toEqual([116.8, -1.2]);
    expect(gen.next().value).toEqual([116.9, -1.1]);
    expect(gen.next().done).toBe(true);

    const emptyLayer = makeTreeVectorLayer({ spatial_results: [] });
    expect(computeLayerSpatialBounds(emptyLayer)).toBeNull();
  });

  it("resolveDisplayFields infers % and px units consistently and getFeatureDisplayName supports grid cell", () => {
    const fields = resolveDisplayFields(null, [
      {
        cell: "r3c2",
        total_pixels: 750000,
        canopy_pixels: 232507,
        canopy_pct: 31.0009,
        dominant_pct: 78.14,
      },
    ]);

    const unitByKey = new Map(fields.map((f) => [f.key, f.unit]));
    expect(unitByKey.get("total_pixels")).toBe("px");
    expect(unitByKey.get("canopy_pixels")).toBe("px");
    expect(unitByKey.get("canopy_pct")).toBe("%");
    expect(unitByKey.get("dominant_pct")).toBe("%");

    expect(getFeatureDisplayName({ properties: { cell: "r3c2" } }, 5)).toBe("Cell r3c2");
  });

  it("buildSpatialResultMiniPopupHtml renders Spatial Reference block, Detail trigger, XSS escaping, and zero table/image", () => {
    const multiFeatureHtml = buildSpatialResultMiniPopupHtml({
      layerId: "cond_zone_01",
      layerName: 'Condition <script>alert("x")</script>',
      geomType: "Polygon",
      displayColor: "#22c55e",
      featureIndex: 7,
      featureCount: 12,
      featureLabel: "Cell r3c2",
      aoiName: "Demo Area",
      center: [28.038865, -82.697452],
      bounds: {
        minLon: -82.69786,
        minLat: 28.0384,
        maxLon: -82.69705,
        maxLat: 28.03933,
      },
      executionId: "exec_20261213_05da6b3e",
    });

    expect(multiFeatureHtml).toContain('data-action="open-sp-result-detail"');
    expect(multiFeatureHtml).toContain('data-layer-id="cond_zone_01"');
    expect(multiFeatureHtml).toContain('data-feature-index="7"');
    expect(multiFeatureHtml).toContain("Cell r3c2");
    expect(multiFeatureHtml).toContain("Demo Area");
    expect(multiFeatureHtml).toContain("28.038865, -82.697452");
    expect(multiFeatureHtml).toContain("[-82.69786, 28.03840, -82.69705, 28.03933]");
    expect(multiFeatureHtml).toContain("cond_zone_01");
    expect(multiFeatureHtml).toContain("exec_20261213_05da6b3e");
    expect(multiFeatureHtml).not.toContain("<script>");
    expect(multiFeatureHtml).not.toContain("<table");
    expect(multiFeatureHtml).not.toContain("<img");
    expect(multiFeatureHtml).not.toMatch(/No Image/i);

    const singleOverlayHtml = buildSpatialResultMiniPopupHtml({
      layerId: "ov_browning_01",
      layerName: "Browning Mask",
      geomType: "ImageOverlay",
      featureIndex: 0,
      featureCount: 1,
      featureLabel: "Cell r1c1",
    });

    expect(singleOverlayHtml).toContain('data-layer-id="ov_browning_01"');
    expect(singleOverlayHtml).toContain('data-feature-index="0"');
    expect(singleOverlayHtml).not.toContain("Cell r1c1");
  });
});
