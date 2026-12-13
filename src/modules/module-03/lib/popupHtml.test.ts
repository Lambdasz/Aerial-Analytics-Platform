import { describe, expect, it, vi } from "vitest";
import type { AoiFeature } from "../types/aoi";
import type { AnnotationFeature } from "../types/layer";

vi.mock("./leaflet/spatialLayerBuilder", () => ({
  resolveOrthoDisplayUrl: () => null,
}));

import { buildAnnotationPopupHtml, buildAoiPopupHtml } from "./popupHtml";

const injectedHtml = '<img src=x onerror="alert(1)">';

describe("popupHtml", () => {
  it("escapes unparseable AOI timestamps before rendering them as HTML", () => {
    const aoi: AoiFeature = {
      type: "Feature",
      properties: {
        aoi_id: "aoi-1",
        name: "Test AOI",
        calculated_area_sq_m: 100,
        perimeter_m: 40,
        created_at: injectedHtml,
      },
      geometry: {
        type: "Polygon",
        coordinates: [],
      },
    };

    const html = buildAoiPopupHtml(aoi);

    expect(html).toContain("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
    expect(html).not.toContain(injectedHtml);
  });

  it("escapes unparseable annotation timestamps before rendering them as HTML", () => {
    const annotation: AnnotationFeature = {
      id: "annotation-1",
      text: "Test annotation",
      geometry: {
        type: "Point",
        coordinates: [0, 0],
      },
      created_at: injectedHtml,
    };

    const html = buildAnnotationPopupHtml(annotation);

    expect(html).toContain("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
    expect(html).not.toContain(injectedHtml);
  });
});
