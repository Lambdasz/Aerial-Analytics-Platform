import { describe, expect, it } from "vitest";
import type { PluginSummary } from "../types/plugin";
import {
  applyFixOrder,
  batchPluginIdsPayload,
  derivePreflightUiState,
  findLocalOrderViolations,
  moveIdByStep,
  reconcilePluginOrder,
  reorderIds,
  resolveOrderedPlugins,
  resolveSelectedPlugins,
  sortPluginsTopologically,
} from "./batchRunUtils";

function makePlugin(
  id: string,
  name: string,
  consumes: PluginSummary["consumes"] = [],
): PluginSummary {
  return {
    id,
    name,
    version: "1.0.0",
    author: "Test",
    category: "vegetation",
    description: `${name} desc`,
    tags: [],
    runtime_type: "binary",
    enabled: true,
    health_status: "healthy",
    consumes,
  };
}

const m4Rule = {
  from_plugin: "rgb-vegetation-detection",
  artifact: "vegetation_mask",
  path_param: "mask_path",
};

const M4 = makePlugin("rgb-vegetation-detection", "RGB Vegetation Detection");
const M5 = makePlugin("vegetation-coverage-analytics", "Vegetation Coverage Analytics", [m4Rule]);
const M6 = makePlugin("vegetation-condition-analysis", "RGB Vegetation Condition Analysis", [
  m4Rule,
]);
const TREE = makePlugin("tree-detection", "Tree Detection");

describe("batchRunUtils", () => {
  it("sorts producers before consumers and handles cycles deterministically", () => {
    const sorted = sortPluginsTopologically([M6, M5, M4]);
    expect(sorted.map((p) => p.id)).toEqual([
      "rgb-vegetation-detection",
      "vegetation-condition-analysis",
      "vegetation-coverage-analytics",
    ]);

    const cycB = makePlugin("b-plug", "Beta", [
      { from_plugin: "a-plug", artifact: "x", path_param: "p" },
    ]);
    const cycA = makePlugin("a-plug", "Alpha", [
      { from_plugin: "b-plug", artifact: "y", path_param: "p" },
    ]);
    expect(sortPluginsTopologically([cycB, cycA]).map((p) => p.id)).toEqual(["a-plug", "b-plug"]);
  });

  it("reconciles saved order, drops missing plugins, and inserts new producer ahead of consumers", () => {
    expect(reconcilePluginOrder([M6, M5, M4], [])).toEqual([M4.id, M6.id, M5.id]);

    // Saved custom order [M5, M6] + deprecated "old-plug", then M4 is newly installed.
    expect(reconcilePluginOrder([M4, M5, M6, TREE], [M5.id, "old-plug", M6.id])).toEqual([
      M4.id,
      M5.id,
      M6.id,
      TREE.id,
    ]);
  });

  it("reorders IDs immutably via drag target index and arrow step deltas", () => {
    const start = [M4.id, M5.id, M6.id];
    expect(reorderIds(start, M6.id, 0)).toEqual([M6.id, M4.id, M5.id]);
    expect(reorderIds(start, M4.id, 99)).toEqual([M5.id, M6.id, M4.id]);
    expect(reorderIds(start, "missing", 0)).toEqual(start);
    expect(start).toEqual([M4.id, M5.id, M6.id]);

    expect(moveIdByStep(start, M5.id, -1)).toEqual([M5.id, M4.id, M6.id]);
    expect(moveIdByStep(start, M4.id, -1)).toEqual(start);
    expect(moveIdByStep(start, M5.id, 1)).toEqual([M4.id, M6.id, M5.id]);
    expect(moveIdByStep(start, M6.id, 1)).toEqual(start);
  });

  it("preserves user order in selection resolution and always sends explicit pluginIds", () => {
    const ordered = resolveOrderedPlugins([M4, M5, M6], [M6.id, M4.id, M5.id]);
    expect(ordered.map((p) => p.id)).toEqual([M6.id, M4.id, M5.id]);

    const selected = resolveSelectedPlugins(ordered, [M5.id, M6.id]);
    expect(selected.map((p) => p.id)).toEqual([M6.id, M5.id]);

    // Even when all enabled plugins are selected, payload must stay explicit & ordered.
    expect(batchPluginIdsPayload(ordered)).toEqual([M6.id, M4.id, M5.id]);
  });

  it("detects wrong dependency order and applies 1-click fixes without disturbing unrelated items", () => {
    const wrongOrdered = resolveOrderedPlugins([M4, M5, TREE], [M5.id, TREE.id, M4.id]);
    const violations = findLocalOrderViolations(wrongOrdered);
    expect(violations).toEqual([
      {
        consumerId: M5.id,
        consumerName: M5.name,
        producerId: M4.id,
        producerName: M4.name,
        artifact: "vegetation_mask",
      },
    ]);

    expect(findLocalOrderViolations([M4, M5, M6])).toEqual([]);

    const fixedOrder = applyFixOrder(
      [TREE.id, M5.id, M4.id],
      [M5.id, M4.id],
      [M4, M5, TREE],
      false,
    );
    expect(fixedOrder.orderedIds).toEqual([TREE.id, M4.id, M5.id]);
    expect(fixedOrder.selectedIds).toEqual([M4.id, M5.id]);

    const addedProducer = applyFixOrder([TREE.id, M5.id, M4.id], [M5.id], [M4, M5, TREE], true);
    expect(addedProducer.orderedIds).toEqual([TREE.id, M4.id, M5.id]);
    expect(addedProducer.selectedIds).toEqual([M4.id, M5.id]);
  });

  it("derivePreflightUiState clears error when inspectKey changes, clears, or recovers", () => {
    const failedKey1 = { key: "session:s1|m5", report: null, error: "DB error" };
    expect(derivePreflightUiState("session:s1|m5", failedKey1)).toEqual({
      isChecking: false,
      report: null,
      error: "DB error",
    });

    // Switching scope / reordering clears old error immediately while loading key2.
    expect(derivePreflightUiState("session:s2|m5", failedKey1)).toEqual({
      isChecking: true,
      report: null,
      error: null,
    });

    // Deselecting all consumer plugins (inspectKey = null) clears checking + error.
    expect(derivePreflightUiState(null, failedKey1)).toEqual({
      isChecking: false,
      report: null,
      error: null,
    });

    // Successful inspection for new key surfaces ready report and zero error.
    const okReport = {
      ready: true,
      analysableImageCount: 2,
      skippedDngs: 0,
      storedReady: [],
      issues: [],
      suggestedPluginIds: [],
    };
    expect(
      derivePreflightUiState("session:s2|m5", {
        key: "session:s2|m5",
        report: okReport,
        error: null,
      }),
    ).toEqual({
      isChecking: false,
      report: okReport,
      error: null,
    });
  });
});
