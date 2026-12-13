import { describe, expect, it } from "vitest";
import type { LayerState } from "../types/layer";
import {
  LAYER_PANE_Z_MAX,
  LAYER_PANE_Z_MIN,
  applyLayerOrder,
  ensureLayerPane,
  layerPaneName,
  layerPaneZIndex,
  moveLayerId,
  moveLayerWithinView,
  type PaneHost,
} from "./layerOrder";

const layer = (layer_id: string, category: string): LayerState => ({
  layer_id,
  layer_name: layer_id,
  category,
  is_visible: true,
  opacity: 1,
  z_index: 0,
});

const ids = (layers: LayerState[]) => layers.map((l) => l.layer_id);

describe("applyLayerOrder", () => {
  const photos = layer("flight_photos", "image_overlay");
  const ortho = layer("ortho", "raster");
  const result = layer("veg_mask", "spatial_result");

  it("puts results above photos above orthos when nothing is saved", () => {
    expect(ids(applyLayerOrder([photos, ortho, result], []))).toEqual([
      "veg_mask",
      "flight_photos",
      "ortho",
    ]);
  });

  it("follows the saved order and places new layers on top", () => {
    const ordered = applyLayerOrder([photos, ortho, result], ["ortho", "flight_photos"]);
    expect(ids(ordered)).toEqual(["veg_mask", "ortho", "flight_photos"]);
  });

  it("gives the top layer the highest pane z-index", () => {
    const [top, middle, bottom] = applyLayerOrder([photos, ortho, result], []);
    expect(top.z_index).toBeGreaterThan(middle.z_index);
    expect(middle.z_index).toBeGreaterThan(bottom.z_index);
    expect(bottom.z_index).toBe(LAYER_PANE_Z_MIN);
  });
});

describe("layerPaneZIndex", () => {
  it("stays inside the raster band", () => {
    expect(layerPaneZIndex(0, 500)).toBe(LAYER_PANE_Z_MAX);
    expect(layerPaneZIndex(499, 500)).toBe(LAYER_PANE_Z_MIN);
  });
});

describe("moveLayerId", () => {
  it("moves an id to the target position", () => {
    expect(moveLayerId(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(moveLayerId(["a", "b", "c"], "a", 2)).toEqual(["b", "c", "a"]);
  });

  it("leaves the list unchanged for an unknown id", () => {
    expect(moveLayerId(["a", "b"], "x", 0)).toEqual(["a", "b"]);
  });
});

describe("moveLayerWithinView", () => {
  const all = ["r1", "p", "o1", "r2", "o2"];

  it("moves within a filtered view and keeps hidden layers in place", () => {
    // View shows only orthos: o1, o2. Drag o2 to the top of the view.
    expect(moveLayerWithinView(all, ["o1", "o2"], "o2", 0)).toEqual(["r1", "p", "o2", "o1", "r2"]);
  });

  it("drops after the last visible layer", () => {
    expect(moveLayerWithinView(all, ["o1", "o2"], "o1", 1)).toEqual(["r1", "p", "r2", "o2", "o1"]);
  });

  it("matches moveLayerId when nothing is filtered", () => {
    expect(moveLayerWithinView(all, all, "o2", 1)).toEqual(moveLayerId(all, "o2", 1));
  });
});

describe("ensureLayerPane", () => {
  it("creates the pane once and updates its z-index", () => {
    const panes = new Map<string, HTMLElement>();
    const host: PaneHost = {
      getPane: (name) => panes.get(name),
      createPane: (name) => {
        const el = {
          style: { zIndex: "" },
          classList: { add: () => undefined },
        } as unknown as HTMLElement;
        panes.set(name, el);
        return el;
      },
    };
    const name = ensureLayerPane(host, "ortho:1/a", 250);
    expect(name).toBe(layerPaneName("ortho:1/a"));
    expect(name).toMatch(/^[A-Za-z0-9_-]+$/);
    ensureLayerPane(host, "ortho:1/a", 300);
    expect(panes.size).toBe(1);
    expect(panes.get(name)?.style.zIndex).toBe("300");
  });
});
