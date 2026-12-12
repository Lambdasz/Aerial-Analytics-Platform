import { describe, expect, it } from "vitest";
import {
  addManualDraftDetection,
  buildDensityGrid,
  buildSaveReviewRequest,
  calculateTreeDensity,
  computeDraftMetrics,
  createDraftFromDetail,
  formatDurationMs,
  removeDraftDetection,
  restoreDraftDetection,
  updateDraftDetection,
  validateEditableTree,
} from "./treeDetectionLogic";
import type { TreeDetectionRunDetail } from "./types";

function sampleDetail(): TreeDetectionRunDetail {
  return {
    summary: {
      id: "run-1",
      imageId: "img-1",
      imageFilename: "sample_forest_1_osbs.jpg",
      imagePath: "/data/sample_forest_1_osbs.jpg",
      sessionId: "sess-1",
      sessionName: "Flight 1",
      executionId: "exec_1",
      treeCount: 2,
      treeDensity: 12.5,
      treeDensityUnit: "per_ha",
      analysisAreaM2: 1600,
      avgConfidence: 0.75,
      confidenceThreshold: 0.2,
      modelName: "deepforest",
      executionStatus: "success",
      executionDevice: "cuda",
      deviceName: "NVIDIA GeForce RTX 2050",
      mixedPrecision: true,
      modelCacheHit: true,
      totalTimeMs: 4200,
      preprocessTimeMs: 30,
      modelLoadTimeMs: 900,
      inferenceTimeMs: 2200,
      postprocessTimeMs: 20,
      createdAt: "2026-12-12T10:00:00Z",
      hasReview: false,
      pluginOutputPath: "/runs/exec_1_plugin_output.json",
      treePointsPath: "/runs/exec_1_tree_points.geojson",
      overlayPath: "/runs/exec_1_detection_overlay.png",
      bounds: [116.853, -1.245, 116.854, -1.244],
    },
    detections: [
      {
        detection_id: "IMG-deepforest-0001",
        bbox: { x_min: 10, y_min: 10, x_max: 50, y_max: 50 },
        confidence: 0.9,
        center: { latitude: -1.2443, longitude: 116.8533 },
        area_m2: 16,
      },
      {
        detection_id: "IMG-deepforest-0002",
        bbox: { x_min: 100, y_min: 100, x_max: 140, y_max: 140 },
        confidence: 0.6,
        center: { latitude: -1.2447, longitude: 116.8537 },
        area_m2: 18,
      },
    ],
    statistics: {
      total_trees: 2,
      avg_confidence: 0.75,
      counted_at: "2026-12-12T10:00:00Z",
      density_value: 12.5,
      density_unit: "per_ha",
      area_m2: 1600,
      removed_low_confidence: 1,
      threshold_used: 0.2,
      plot_id: null,
      trees_outside_area: 0,
    },
    metadata: {
      plugin_version: "1.1.0",
      model_name: "deepforest",
      model_version: "weecology/deepforest-tree@main",
      executed_at: "2026-12-12T10:00:00Z",
      device: "cuda",
      device_name: "NVIDIA GeForce RTX 2050",
      cuda_available: true,
      mixed_precision: true,
      cache_hit: true,
      cache_dir: null,
      fallback_reason: null,
      image_id: "IMG",
      project_id: "sess-1",
      processing_time_s: 4.2,
      timings: {
        preprocess_time_ms: 30,
        model_load_time_ms: 900,
        inference_time_ms: 2200,
        postprocess_time_ms: 20,
        total_time_ms: 4200,
      },
      georeference: null,
      source_image_path: "/data/sample_forest_1_osbs.jpg",
      warnings: [],
    },
    bounds: [116.853, -1.245, 116.854, -1.244],
    overlayDataUrl: null,
    review: null,
  };
}

describe("Module 7 tree density and manual review logic", () => {
  it("computes tree density accurately in per_ha and per_m2", () => {
    expect(calculateTreeDensity(45, 1600, "per_ha")).toBeCloseTo(281.25, 6);
    expect(calculateTreeDensity(45, 1600, "per_m2")).toBeCloseTo(0.028125, 8);
    expect(calculateTreeDensity(0, 1600, "per_ha")).toBe(0);
    expect(calculateTreeDensity(10, 0, "per_ha")).toBeNull();
  });

  it("supports edit, remove, restore, and manual addition draft transitions", () => {
    const detail = sampleDetail();
    let draft = createDraftFromDetail(detail);
    expect(computeDraftMetrics(draft, 1600).hasUnsavedChanges).toBe(false);

    draft = updateDraftDetection(draft, "IMG-deepforest-0001", { confidence: 0.8 });
    draft = removeDraftDetection(draft, "IMG-deepforest-0002");
    const added = addManualDraftDetection(draft, -1.2445, 116.8535, 1.0, 20);
    draft = added.draft;

    expect(added.addedId).toBe("manual-0001");
    const metrics = computeDraftMetrics(draft, 1600);
    expect(metrics.activeCount).toBe(2);
    expect(metrics.removedCount).toBe(1);
    expect(metrics.editedCount).toBe(1);
    expect(metrics.addedCount).toBe(1);
    expect(metrics.avgConfidence).toBeCloseTo(0.9, 6);
    expect(metrics.densityPerHa).toBeCloseTo(12.5, 6);
    expect(metrics.hasUnsavedChanges).toBe(true);

    const request = buildSaveReviewRequest(detail, draft);
    expect(request.removeDetectionIds).toEqual(["IMG-deepforest-0002"]);
    expect(request.editedDetections).toHaveLength(1);
    expect(request.manualAdditions).toHaveLength(1);

    // Restoring the removed tree brings count to 3
    draft = restoreDraftDetection(draft, "IMG-deepforest-0002");
    expect(computeDraftMetrics(draft, 1600).activeCount).toBe(3);
  });

  it("validates confidence, coordinates, and crown area bounds", () => {
    expect(
      Object.keys(
        validateEditableTree({ confidence: 0.85, latitude: -1.24, longitude: 116.85, areaM2: 14 }),
      ),
    ).toEqual([]);
    const errors = validateEditableTree({
      confidence: 1.5,
      latitude: 95,
      longitude: -200,
      areaM2: 0,
    });
    expect(errors.confidence).toBeTruthy();
    expect(errors.latitude).toBeTruthy();
    expect(errors.longitude).toBeTruthy();
    expect(errors.areaM2).toBeTruthy();
  });

  it("aggregates real detections into spatial density grid cells without synthetic points", () => {
    const detail = sampleDetail();
    const draft = createDraftFromDetail(detail);
    const cells = buildDensityGrid(draft.items, detail.bounds, 2);
    expect(cells.reduce((sum, cell) => sum + cell.count, 0)).toBe(2);
    expect(cells.every((cell) => cell.densityPerHa > 0 && cell.intensity > 0)).toBe(true);
    expect(buildDensityGrid([], detail.bounds, 4)).toEqual([]);
  });

  it("formats execution durations cleanly", () => {
    expect(formatDurationMs(42)).toBe("42 ms");
    expect(formatDurationMs(2350)).toBe("2.35 s");
    expect(formatDurationMs(65_000)).toBe("1m 5.0s");
  });
});
