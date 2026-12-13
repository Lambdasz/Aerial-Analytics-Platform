import { describe, expect, it } from "vitest";
import type { LayerState } from "../types/layer";
import {
  ANNOTATIONS_LAYER_ID,
  AOI_LAYER_ID,
  LAYER_PANE_Z_MAX,
  LAYER_PANE_Z_MIN,
  applyLayerOrder,
  ensureLayerPane,
  extractSavedOrderFromDbLayers,
  layerPaneName,
  layerPaneZIndex,
  moveLayerId,
  moveLayerWithinView,
  partitionDbLayerRows,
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
  const photos = layer("flight_session:ses_1", "image_overlay");
  const ortho = layer("ortho", "raster");
  const result = layer("veg_mask", "spatial_result");

  it("puts results above photos above orthos when nothing is saved", () => {
    expect(ids(applyLayerOrder([photos, ortho, result], []))).toEqual([
      "veg_mask",
      "flight_session:ses_1",
      "ortho",
    ]);
  });

  it("follows the saved order and places new layers on top", () => {
    const ordered = applyLayerOrder([photos, ortho, result], ["ortho", "flight_session:ses_1"]);
    expect(ids(ordered)).toEqual(["veg_mask", "ortho", "flight_session:ses_1"]);
  });

  it("gives the top layer the highest pane z-index", () => {
    const [top, middle, bottom] = applyLayerOrder([photos, ortho, result], []);
    expect(top.z_index).toBeGreaterThan(middle.z_index);
    expect(middle.z_index).toBeGreaterThan(bottom.z_index);
    expect(bottom.z_index).toBe(LAYER_PANE_Z_MIN);
  });

  it("ranks all 5 unified GIS layer categories cleanly and lets Flight Photo override vectors, AOI, and annotations", () => {
    const aoi = layer(AOI_LAYER_ID, "aoi");
    const annotations = layer(ANNOTATIONS_LAYER_ID, "annotation");

    const defaultOrdered = applyLayerOrder([ortho, photos, aoi, result, annotations], []);
    expect(ids(defaultOrdered)).toEqual([
      ANNOTATIONS_LAYER_ID,
      "veg_mask",
      AOI_LAYER_ID,
      "flight_session:ses_1",
      "ortho",
    ]);

    const photoOnTop = applyLayerOrder(
      [ortho, photos, aoi, result, annotations],
      ["flight_session:ses_1", ANNOTATIONS_LAYER_ID, "veg_mask", AOI_LAYER_ID, "ortho"],
    );
    const zById = new Map(photoOnTop.map((l) => [l.layer_id, l.z_index]));
    expect(zById.get("flight_session:ses_1")).toBeGreaterThan(zById.get(ANNOTATIONS_LAYER_ID) ?? 0);
    expect(zById.get("flight_session:ses_1")).toBeGreaterThan(zById.get("veg_mask") ?? 0);
    expect(zById.get("flight_session:ses_1")).toBeGreaterThan(zById.get(AOI_LAYER_ID) ?? 0);
    expect(LAYER_PANE_Z_MAX).toBeLessThan(450);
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

describe("SQLite layer persistence helpers", () => {
  it("partitionDbLayerRows separates persistent layers from synthetic prefs without ghost layers", () => {
    const dbRows: LayerState[] = [
      {
        layer_id: "ortho_1",
        layer_name: "Ortho 1",
        category: "raster",
        is_visible: false,
        opacity: 0.4,
        z_index: 240,
        source_type: "raster",
        source_id: "ortho_1",
      },
      {
        layer_id: "flight_session:ses_1",
        layer_name: "Sesi 1",
        category: "image_overlay",
        is_visible: true,
        opacity: 0.55,
        z_index: 440,
        source_type: "session_images",
        source_id: "ses_1",
      },
      {
        layer_id: AOI_LAYER_ID,
        layer_name: "Area of Interest (AOI)",
        category: "aoi",
        is_visible: false,
        opacity: 0.3,
        z_index: 439,
        source_type: "aoi",
        source_id: AOI_LAYER_ID,
      },
      {
        layer_id: ANNOTATIONS_LAYER_ID,
        layer_name: "Spatial Annotations",
        category: "annotation",
        is_visible: true,
        opacity: 0.85,
        z_index: 438,
        source_type: "annotation",
        source_id: ANNOTATIONS_LAYER_ID,
      },
    ];

    const { persistentLayers, savedPrefsById } = partitionDbLayerRows(dbRows);
    expect(ids(persistentLayers)).toEqual(["ortho_1"]);
    expect(savedPrefsById["flight_session:ses_1"]).toEqual({ is_visible: true, opacity: 0.55 });
    expect(savedPrefsById["ses_1"]).toEqual({ is_visible: true, opacity: 0.55 });
    expect(savedPrefsById[AOI_LAYER_ID]).toEqual({ is_visible: false, opacity: 0.3 });
    expect(savedPrefsById[ANNOTATIONS_LAYER_ID]).toEqual({ is_visible: true, opacity: 0.85 });
  });

  it("extractSavedOrderFromDbLayers restores top-first order only for explicitly ordered layers", () => {
    const dbRows: LayerState[] = [
      { ...layer("new_sp_result", "spatial_result"), z_index: 5 },
      { ...layer("new_ortho", "raster"), z_index: 10 },
      { ...layer("flight_session:ses_1", "image_overlay"), z_index: 440 },
      { ...layer("ortho_saved", "raster"), z_index: 438 },
      { ...layer(AOI_LAYER_ID, "aoi"), z_index: 439 },
    ];

    const restoredOrder = extractSavedOrderFromDbLayers(dbRows);
    expect(restoredOrder).toEqual(["flight_session:ses_1", AOI_LAYER_ID, "ortho_saved"]);

    // Applying restored order places fresh layers on top by defaultRank while preserving saved order below
    const finalOrder = applyLayerOrder(dbRows, restoredOrder);
    expect(ids(finalOrder)).toEqual([
      "new_sp_result",
      "new_ortho",
      "flight_session:ses_1",
      AOI_LAYER_ID,
      "ortho_saved",
    ]);
  });

  it("treats per-session aoi_session and annotation_session rows as synthetic preferences and allows independent reordering", () => {
    const dbRows: LayerState[] = [
      {
        layer_id: "aoi_session:ses_1",
        layer_name: "AOI · Sesi 1",
        category: "aoi",
        is_visible: false,
        opacity: 0.4,
        z_index: 439,
        source_type: "aoi",
        source_id: "ses_1",
        project_id: "proj_a",
        session_id: "ses_1",
      },
      {
        layer_id: "annotation_session:ses_2",
        layer_name: "Annotations · Sesi 2",
        category: "annotation",
        is_visible: true,
        opacity: 0.85,
        z_index: 440,
        source_type: "annotation",
        source_id: "ses_2",
        project_id: "proj_a",
        session_id: "ses_2",
      },
      {
        layer_id: "ortho_1",
        layer_name: "Ortho",
        category: "raster",
        is_visible: true,
        opacity: 1,
        z_index: 438,
        source_type: "raster",
        source_id: "ortho_1",
        project_id: "proj_a",
      },
    ];

    const { persistentLayers, savedPrefsById } = partitionDbLayerRows(dbRows);
    expect(ids(persistentLayers)).toEqual(["ortho_1"]);
    expect(savedPrefsById["aoi_session:ses_1"]).toEqual({ is_visible: false, opacity: 0.4 });
    expect(savedPrefsById["annotation_session:ses_2"]).toEqual({ is_visible: true, opacity: 0.85 });

    const restored = extractSavedOrderFromDbLayers(dbRows);
    expect(restored).toEqual(["annotation_session:ses_2", "aoi_session:ses_1", "ortho_1"]);
  });
});
